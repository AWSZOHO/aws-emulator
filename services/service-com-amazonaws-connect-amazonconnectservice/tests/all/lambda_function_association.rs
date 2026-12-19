// SPDX-License-Identifier: CC0-1.0

//! `AssociateLambdaFunction`, `ListLambdaFunctions` and `DisassociateLambdaFunction` end to
//! end over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: an associate records the function its `FunctionArn` names on the
//! instance its `InstanceId` names — one record per function, carrying that ARN verbatim —
//! and the listing of that instance reports exactly the ARNs its records hold, in ascending
//! ARN order, one page at a time; a disassociation drops the record it names, and a function
//! no record names leaves the set as it was. A request the service cannot read is refused 400
//! before anything is resolved (a path label outside the identifier's modelled bound, a
//! `FunctionArn` that names no Lambda function), an `InstanceId` the account does not hold
//! is 404, a function the instance already holds is 409 — unless the request REPEATS the
//! call that associated it, the same `@idempotencyToken` naming the same function, which
//! reports that association again — and an instance already holding as many functions as the
//! store keeps is 402. After any refusal the instance holds exactly the records it held
//! before.
//!
//! The rows span what the rule generalises over: the FORM the function's ARN takes (its
//! partition, Region and account, a version qualifier, a name at the member's modelled length
//! maximum), how many functions one instance holds, and the page size a listing asks for.
//!
//! What this suite does NOT assert is the hop into Lambda: that needs Lambda mounted beside
//! this service, so the function's existence and the grant the associate leaves on it are
//! pinned in `core/router/tests/all/connect_lambda_function_association.rs`. With no Lambda
//! to ask, the function is judged against nothing and the reference is stored as it stands,
//! which is what the rows here show.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::harness::{connect_managed, query, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

impl Connect {
    /// `AssociateLambdaFunction`: `PUT /instance/{InstanceId}/lambda-function`.
    async fn associate_lambda_function(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer(
            "PUT",
            &format!("/instance/{instance_id}/lambda-function"),
            Some(body),
        )
        .await
    }

    /// `ListLambdaFunctions`: `GET /instance/{InstanceId}/lambda-functions`.
    async fn list_lambda_functions(
        &self,
        instance_id: &str,
        max_results: Option<i32>,
        token: Option<&str>,
    ) -> Answer {
        self.send_answer(
            "GET",
            &format!(
                "/instance/{instance_id}/lambda-functions{}",
                query(max_results, token, "", &[])
            ),
            None,
        )
        .await
    }

    /// `DisassociateLambdaFunction`: `DELETE /instance/{InstanceId}/lambda-function`, with
    /// the function as the query parameter the model binds it to.
    async fn disassociate_lambda_function(&self, instance_id: &str, function_arn: &str) -> Answer {
        self.send_answer(
            "DELETE",
            &format!(
                "/instance/{instance_id}/lambda-function?functionArn={}",
                function_arn.replace('%', "%25").replace(':', "%3A")
            ),
            None,
        )
        .await
    }

    /// The function ARNs the store holds for `instance_id`, in the order the records are
    /// keyed — which is the order a listing reports them in.
    fn stored_lambda_functions(&self, instance_id: &str) -> Vec<String> {
        let state = connect_state::service_state(self.engine())
            .expect("the shared in-memory engine carries this service's store");
        let store = state.lock();
        let instance = store
            .instances
            .get(instance_id)
            .unwrap_or_else(|| panic!("the store holds the instance {instance_id}"));
        instance
            .lambda_functions
            .values()
            .map(|record| record.function_arn.clone())
            .collect()
    }

    /// Fill `instance_id`'s record set with `count` functions written straight into the
    /// store, so a suite can stand at the bound the associate refuses past without making
    /// that many requests. Each carries an ARN of the same form the operation accepts.
    fn fill_lambda_functions(&self, instance_id: &str, count: usize) {
        let state = connect_state::service_state(self.engine())
            .expect("the shared in-memory engine carries this service's store");
        let mut store = state.lock();
        let instance = store
            .instances
            .get_mut(instance_id)
            .unwrap_or_else(|| panic!("the store holds the instance {instance_id}"));
        for index in 0..count {
            let function_arn =
                format!("arn:aws:lambda:us-east-1:000000000000:function:filler-{index}");
            instance.lambda_functions.insert(
                function_arn.clone(),
                connect_state::LambdaFunctionRecord {
                    function_arn,
                    grant_id: format!("filler-grant-{index}"),
                    client_token: None,
                },
            );
        }
    }
}

/// The ARNs reported by one `ListLambdaFunctions` answer.
fn reported(answer: &Answer) -> Vec<String> {
    answer.body["LambdaFunctions"]
        .as_array()
        .unwrap_or_else(|| panic!("ListLambdaFunctions answers a list, got {}", answer.body))
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("a function ARN is a string, got {value}"))
                .to_string()
        })
        .collect()
}

/// A function name that makes its ARN exactly as long as `FunctionArn`'s modelled `@length`
/// maximum (`smithy_query(query="shape",shape="FunctionArn")` -> length min 1 max 140): the
/// prefix below is 51 characters, so the name fills the rest.
fn arn_at_the_modelled_maximum() -> String {
    let prefix = "arn:aws:lambda:us-east-1:000000000000:function:";
    let name = "n".repeat(140 - prefix.len());
    format!("{prefix}{name}")
}

/// The function ARNs the success suites are driven over: the forms the rule generalises
/// over.
fn function_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "a function of this Region and account",
            "arn:aws:lambda:us-east-1:000000000000:function:flow-handler".to_string(),
        ),
        (
            "a function of another Region",
            "arn:aws:lambda:eu-west-2:000000000000:function:flow-handler".to_string(),
        ),
        (
            "a function of another account",
            "arn:aws:lambda:us-east-1:123456789012:function:flow-handler".to_string(),
        ),
        (
            "a function of another partition",
            "arn:aws-us-gov:lambda:us-gov-west-1:000000000000:function:flow-handler".to_string(),
        ),
        (
            "a published version of a function",
            "arn:aws:lambda:us-east-1:000000000000:function:flow-handler:7".to_string(),
        ),
        ("an ARN at the member's modelled maximum length", arn_at_the_modelled_maximum()),
    ]
}

/// RULE: an associate records the function it names on the instance it addresses, and the
/// listing of that instance reports every ARN it holds — verbatim, in ascending ARN order.
#[tokio::test]
async fn an_associated_function_reads_back_through_the_listing() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("lambda-functions")).await;

    let empty = connect.list_lambda_functions(&instance_id, None, None).await;
    assert_eq!(
        empty.status, 200,
        "ListLambdaFunctions on a fresh instance got {} {}",
        empty.status, empty.body
    );
    assert!(
        reported(&empty).is_empty(),
        "an instance that has associated nothing reports the empty page, got {}",
        empty.body
    );

    let mut expected: Vec<String> = Vec::new();
    for (case, function_arn) in function_arns() {
        let associated = connect
            .associate_lambda_function(&instance_id, json!({ "FunctionArn": function_arn }))
            .await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: AssociateLambdaFunction({function_arn}) got {} {}",
            associated.status, associated.body
        );

        expected.push(function_arn.clone());
        expected.sort();
        let listed = connect.list_lambda_functions(&instance_id, None, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListLambdaFunctions got {} {}",
            listed.status, listed.body
        );
        let actual = reported(&listed);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The listing is the stored records projected, not a second copy of them.
        let stored = connect.stored_lambda_functions(&instance_id);
        assert_eq!(
            stored, expected,
            "case {case:?}: the store holds {stored:?}, the listing reported {actual:?}"
        );
        assert_eq!(
            listed.body["NextToken"],
            Value::Null,
            "case {case:?}: one page holds every record, got {}",
            listed.body
        );
    }
}

/// RULE: one instance holds one record per function — the same function again is the
/// modelled 409 and adds nothing — while the retry of the call that associated it (the same
/// `ClientToken` naming the same function) reports that association again, and another
/// function is a record of its own.
#[tokio::test]
async fn the_same_function_is_associated_once() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("lambda-dupes")).await;

    for (case, function_arn) in function_arns() {
        let token = format!("token-for-{case}");
        let first = connect
            .associate_lambda_function(
                &instance_id,
                json!({ "FunctionArn": function_arn, "ClientToken": token }),
            )
            .await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first associate got {} {}",
            first.status, first.body
        );
        let before = connect.stored_lambda_functions(&instance_id);

        // The RETRY: the same token naming the same function reports the association it
        // already made.
        let retried = connect
            .associate_lambda_function(
                &instance_id,
                json!({ "FunctionArn": function_arn, "ClientToken": token }),
            )
            .await;
        assert_eq!(
            retried.status, 200,
            "case {case:?}: the retry under the same token got {} {}",
            retried.status, retried.body
        );
        assert_eq!(
            connect.stored_lambda_functions(&instance_id),
            before,
            "case {case:?}: the retry stores nothing new"
        );

        // Another call for the same function is not that retry: the function is taken.
        let again = connect
            .associate_lambda_function(
                &instance_id,
                json!({ "FunctionArn": function_arn, "ClientToken": format!("other-{case}") }),
            )
            .await;
        assert_eq!(
            again.status, 409,
            "case {case:?}: the second associate of the same function got {} {}",
            again.status, again.body
        );
        assert_eq!(
            again.error_code, "ResourceConflictException",
            "case {case:?}: expected ResourceConflictException, got {:?} {}",
            again.error_code, again.body
        );
        assert_eq!(
            again.body["Message"],
            json!(format!(
                "The Lambda function {function_arn} is already associated with instance \
                 {instance_id}"
            )),
            "case {case:?}: got {}",
            again.body
        );
        assert_eq!(
            connect.stored_lambda_functions(&instance_id),
            before,
            "case {case:?}: a refused associate adds nothing"
        );
    }
}

/// RULE: a request the service cannot read is refused 400 before anything is resolved, an
/// `InstanceId` the account does not hold is 404 — and nothing is stored either way.
///
/// The rows span the classes: a path label one past the identifier's modelled `@length`
/// maximum, values that name no Lambda function (another service's resource, a Lambda
/// resource of another kind, text that is no ARN at all), and an identifier of the minted
/// form that names no instance.
#[tokio::test]
async fn a_request_the_service_cannot_serve_stores_nothing() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("lambda-refusals")).await;

    /// One refused request: the label it addresses, the `FunctionArn` it carries, and the
    /// status, error code and message the service answers with.
    struct Refusal {
        case: &'static str,
        label: String,
        function_arn: &'static str,
        status: u16,
        code: &'static str,
        message: String,
    }

    const HELD: &str = "arn:aws:lambda:us-east-1:000000000000:function:flow-handler";
    let invalid_function = "Invalid parameter: FunctionArn".to_string();

    let rows = vec![
        Refusal {
            case: "a label one past the identifier's modelled maximum",
            label: "i".repeat(101),
            function_arn: HELD,
            status: 400,
            code: "InvalidRequestException",
            message: "Instance id is not valid".to_string(),
        },
        Refusal {
            case: "a Lambda layer, not a function",
            label: instance_id.clone(),
            function_arn: "arn:aws:lambda:us-east-1:000000000000:layer:shared:1",
            status: 400,
            code: "InvalidParameterException",
            message: invalid_function.clone(),
        },
        Refusal {
            case: "another service's resource",
            label: instance_id.clone(),
            function_arn: "arn:aws:voiceid:us-east-1:000000000000:domain/EXAMPLE1234567890",
            status: 400,
            code: "InvalidParameterException",
            message: invalid_function.clone(),
        },
        Refusal {
            case: "a bare function name, which is no ARN",
            label: instance_id.clone(),
            function_arn: "flow-handler",
            status: 400,
            code: "InvalidParameterException",
            message: invalid_function.clone(),
        },
        Refusal {
            case: "an identifier of the minted form that names no instance",
            label: ABSENT_ID.to_string(),
            function_arn: HELD,
            status: 404,
            code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
    ];

    for row in rows {
        let refused = connect
            .associate_lambda_function(&row.label, json!({ "FunctionArn": row.function_arn }))
            .await;
        assert_eq!(
            refused.status, row.status,
            "case {:?}: expected HTTP {} for {}, got {} {}",
            row.case, row.status, row.function_arn, refused.status, refused.body
        );
        assert_eq!(
            refused.error_code, row.code,
            "case {:?}: expected {}, got {:?} {}",
            row.case, row.code, refused.error_code, refused.body
        );
        assert_eq!(
            refused.body["Message"],
            json!(row.message),
            "case {:?}: expected {:?}, got {}",
            row.case,
            row.message,
            refused.body
        );
        let held = connect.stored_lambda_functions(&instance_id);
        assert!(
            held.is_empty(),
            "case {:?}: a refused associate stores nothing, the instance holds {held:?}",
            row.case
        );
    }

    // The same request the rows were refused for, with a label and an ARN the service reads,
    // is served: what they were refused for is the member each row broke.
    let served = connect
        .associate_lambda_function(&instance_id, json!({ "FunctionArn": HELD }))
        .await;
    assert_eq!(
        served.status, 200,
        "a readable request is served, got {} {}",
        served.status, served.body
    );
}

/// RULE: the listing reports one page at a time, cut on the ARN order the records are held
/// in — every page but the last carries the cursor of the next, the pages of a scan
/// concatenate to the whole set exactly once, and a cursor this service never issued is
/// refused rather than read as a restart.
///
/// The rows span the page sizes: one record a page, several, and more than the instance
/// holds.
#[tokio::test]
async fn the_listing_pages_over_the_records_it_holds() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("lambda-pages")).await;

    let mut expected: Vec<String> = Vec::new();
    for (_, function_arn) in function_arns() {
        let associated = connect
            .associate_lambda_function(&instance_id, json!({ "FunctionArn": function_arn }))
            .await;
        assert_eq!(
            associated.status, 200,
            "setup: AssociateLambdaFunction({function_arn}) got {} {}",
            associated.status, associated.body
        );
        expected.push(function_arn);
    }
    expected.sort();

    for page_size in [1_i32, 2, 5, 25] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let listed = connect
                .list_lambda_functions(&instance_id, Some(page_size), token.as_deref())
                .await;
            assert_eq!(
                listed.status, 200,
                "page size {page_size}: ListLambdaFunctions got {} {}",
                listed.status, listed.body
            );
            let page = reported(&listed);
            assert!(
                page.len() <= page_size as usize,
                "page size {page_size}: a page holds at most that many, got {page:?}"
            );
            walked.extend(page);
            token = listed.body["NextToken"].as_str().map(ToString::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, expected,
            "page size {page_size}: the pages concatenate to the whole set, got {walked:?}"
        );
    }

    // A cursor this service never issued names no position in the scan.
    let refused = connect
        .list_lambda_functions(&instance_id, None, Some("not-a-cursor"))
        .await;
    assert_eq!(
        refused.status, 400,
        "an unissued cursor: expected HTTP 400, got {} {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code, "InvalidParameterException",
        "an unissued cursor: expected InvalidParameterException, got {:?} {}",
        refused.error_code, refused.body
    );
    assert_eq!(
        refused.body["Message"],
        json!(connect_state::INVALID_NEXT_TOKEN_MESSAGE),
        "an unissued cursor: got {}",
        refused.body
    );

    // An `InstanceId` the account does not hold has no set to report.
    let missing = connect.list_lambda_functions(ABSENT_ID, None, None).await;
    assert_eq!(
        missing.status, 404,
        "an absent instance: expected HTTP 404, got {} {}",
        missing.status, missing.body
    );
    assert_eq!(
        missing.body["Message"],
        json!(RESOURCE_NOT_FOUND),
        "an absent instance: got {}",
        missing.body
    );
}

/// RULE: a disassociation drops the record of the function it names, so the listing no
/// longer reports it and the function may be associated again — while a function the
/// instance does not hold leaves the set exactly as it was, because the instance already
/// holds no record of it.
///
/// The rows span what the rule generalises over: which of the functions an instance holds is
/// taken back, and whether the record was there at all.
#[tokio::test]
async fn a_disassociated_function_leaves_the_listing() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("lambda-removals")).await;

    let mut held: Vec<String> = Vec::new();
    for (case, function_arn) in function_arns() {
        let associated = connect
            .associate_lambda_function(&instance_id, json!({ "FunctionArn": function_arn }))
            .await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: setup AssociateLambdaFunction got {} {}",
            associated.status, associated.body
        );
        held.push(function_arn);
    }
    held.sort();

    // A function no record names: the set is left as it was.
    let absent = "arn:aws:lambda:us-east-1:000000000000:function:never-associated";
    let removed = connect.disassociate_lambda_function(&instance_id, absent).await;
    assert_eq!(
        removed.status, 200,
        "a function the instance does not hold got {} {}",
        removed.status, removed.body
    );
    assert_eq!(
        connect.stored_lambda_functions(&instance_id),
        held,
        "removing a record that is not there changes nothing"
    );

    // And each held function in turn, from the middle outwards, so the removal follows the
    // function it names rather than the order they were associated in.
    let order: Vec<String> = held.iter().rev().cloned().collect();
    for function_arn in order {
        let removed = connect
            .disassociate_lambda_function(&instance_id, &function_arn)
            .await;
        assert_eq!(
            removed.status, 200,
            "DisassociateLambdaFunction({function_arn}) got {} {}",
            removed.status, removed.body
        );
        held.retain(|arn| arn != &function_arn);
        let listed = connect.list_lambda_functions(&instance_id, None, None).await;
        assert_eq!(
            listed.status, 200,
            "ListLambdaFunctions got {} {}",
            listed.status, listed.body
        );
        let actual = reported(&listed);
        assert_eq!(
            actual, held,
            "after removing {function_arn}: expected {held:?}, got {actual:?}"
        );
    }

    // A function that was taken back is a function that can be allowed again.
    let again = "arn:aws:lambda:us-east-1:000000000000:function:flow-handler";
    let associated = connect
        .associate_lambda_function(&instance_id, json!({ "FunctionArn": again }))
        .await;
    assert_eq!(
        associated.status, 200,
        "a function that was taken back is allowed again, got {} {}",
        associated.status, associated.body
    );
    assert_eq!(
        connect.stored_lambda_functions(&instance_id),
        vec![again.to_string()],
        "the instance holds the function it was allowed again"
    );
}

/// RULE: the removal reads its two members the way the associate reads them — a path label
/// outside the identifier's modelled bound and a `FunctionArn` that names no Lambda function
/// are refused 400, and an `InstanceId` the account does not hold is 404 — and the set of an
/// instance that does exist is left alone.
#[tokio::test]
async fn a_removal_the_service_cannot_serve_changes_nothing() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("lambda-removal-refusals"))
        .await;
    let held = "arn:aws:lambda:us-east-1:000000000000:function:flow-handler";
    let associated = connect
        .associate_lambda_function(&instance_id, json!({ "FunctionArn": held }))
        .await;
    assert_eq!(
        associated.status, 200,
        "setup AssociateLambdaFunction got {} {}",
        associated.status, associated.body
    );

    // (case, the label addressed, the function named, the status and the error code)
    let rows: Vec<(&str, String, &str, u16, &str)> = vec![
        (
            "a label one past the identifier's modelled maximum",
            "i".repeat(101),
            held,
            400,
            "InvalidRequestException",
        ),
        (
            "a Lambda layer, not a function",
            instance_id.clone(),
            "arn:aws:lambda:us-east-1:000000000000:layer:shared:1",
            400,
            "InvalidParameterException",
        ),
        (
            "a bare function name, which is no ARN",
            instance_id.clone(),
            "flow-handler",
            400,
            "InvalidParameterException",
        ),
        (
            "an identifier of the minted form that names no instance",
            ABSENT_ID.to_string(),
            held,
            404,
            "ResourceNotFoundException",
        ),
    ];

    for (case, label, function_arn, status, code) in rows {
        let refused = connect
            .disassociate_lambda_function(&label, function_arn)
            .await;
        assert_eq!(
            refused.status, status,
            "case {case:?}: expected HTTP {status} for {function_arn}, got {} {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code, code,
            "case {case:?}: expected {code}, got {:?} {}",
            refused.error_code, refused.body
        );
        assert_eq!(
            connect.stored_lambda_functions(&instance_id),
            vec![held.to_string()],
            "case {case:?}: a refused removal drops nothing"
        );
    }
}

/// RULE: an instance already holding as many functions as the store keeps is refused the
/// next one with the modelled 402, and the record set is left exactly as it was — while the
/// one that fills the last place is served.
#[tokio::test]
async fn the_last_place_is_served_and_the_one_past_it_is_refused() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("lambda-bound")).await;

    let bound = connect_state::LAMBDA_FUNCTIONS_PER_INSTANCE_QUOTA;
    // One place left, filled straight into the store so the bound is reached without making
    // that many requests.
    connect.fill_lambda_functions(&instance_id, bound - 1);

    let last = "arn:aws:lambda:us-east-1:000000000000:function:the-last-place";
    let served = connect
        .associate_lambda_function(&instance_id, json!({ "FunctionArn": last }))
        .await;
    assert_eq!(
        served.status, 200,
        "the function filling the last place is served, got {} {}",
        served.status, served.body
    );
    let held = connect.stored_lambda_functions(&instance_id);
    assert_eq!(
        held.len(),
        bound,
        "the instance holds the bound exactly, got {}",
        held.len()
    );

    let past = "arn:aws:lambda:us-east-1:000000000000:function:one-past-the-bound";
    let refused = connect
        .associate_lambda_function(&instance_id, json!({ "FunctionArn": past }))
        .await;
    assert_eq!(
        refused.status, 402,
        "one past the bound: expected HTTP 402, got {} {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code, "ServiceQuotaExceededException",
        "one past the bound: expected ServiceQuotaExceededException, got {:?} {}",
        refused.error_code, refused.body
    );
    assert_eq!(
        refused.body["Message"],
        json!(format!(
            "The maximum number of Lambda functions ({bound}) for this instance has been \
             reached; disassociate a function before associating another"
        )),
        "one past the bound: got {}",
        refused.body
    );
    let after = connect.stored_lambda_functions(&instance_id);
    assert_eq!(
        after.len(),
        bound,
        "a refused associate adds nothing, the instance holds {}",
        after.len()
    );
    assert!(
        !after.iter().any(|arn| arn == past),
        "the refused function is not among the records, got {after:?}"
    );
}
