// SPDX-License-Identifier: CC0-1.0

//! What `AssociateLambdaFunction` TAKES of AWS Lambda, across the two services that own the
//! two halves: Amazon Connect records which functions an instance may use, Lambda owns the
//! function and its resource-based policy.
//!
//! RULE: **the operation exists so the instance can use the function, so the `FunctionArn`
//! is resolved against Lambda when the record is WRITTEN — a function Lambda states it does
//! not hold is refused with Amazon Connect's referenced-resource not-found sentence and
//! nothing is persisted, and a function it does hold is left granted EVERY action the
//! service takes on an instance's function (`lambda:InvokeFunction` and
//! `lambda:GetFunctionConfiguration`), one statement each for the service principal Amazon
//! Connect uses it as, each scoped by BOTH `AWS:SourceAccount` to the account that owns the
//! instance and `AWS:SourceArn` to that instance's ARN; taking the function back off the
//! instance takes every statement of that grant back.** The statements of one association's
//! grant share the identifier Amazon Connect minted for it, so the grant is told apart from
//! any other the function holds.
//!
//! `AddPermission` "grants a principal permission to use a function" and `GetPolicy` "returns
//! the resource-based IAM policy for a function, version, or alias", so what the policy says
//! is read where a client reads it — through Lambda's own `GetPolicy` — rather than off any
//! emulator internal, and what Amazon Connect recorded is read through its own
//! `ListLambdaFunctions`.
//!
//! The rows span what the rule generalises over: whether Lambda holds the function at all and
//! how an ARN misses one it does hold (its name, its Region, its account, a version
//! qualifier), and how many functions one instance is allowed to use.
//!
//! Two crates have to agree for that to hold, so the suite lives here rather than in either
//! one. The harness is the one the integration-association grant suite stands up, so both
//! drive the same two services over one shared engine.

use serde_json::{json, Value};

use crate::connect_integration_association_lambda_grant::{
    build_router, call, create_function, create_instance, connect_statements, policy_statements,
    Answered, ACCOUNT, REFERENCED_RESOURCE_NOT_FOUND, REGION,
};
use smithy_server_runtime::MultiServiceRouter;

/// The actions an instance is granted on a function it may use, and the suffix each
/// statement's own identifier carries. Written out here rather than read off the
/// implementation, so the suite pins the values themselves.
const INVOKE_ACTION: &str = "lambda:InvokeFunction";
const GET_CONFIGURATION_ACTION: &str = "lambda:GetFunctionConfiguration";

/// `AssociateLambdaFunction` on `instance_id`.
async fn associate_function(
    router: &MultiServiceRouter,
    instance_id: &str,
    function_arn: &str,
) -> Answered {
    call(
        router,
        "connect",
        "PUT",
        &format!("/instance/{instance_id}/lambda-function"),
        Some(json!({ "FunctionArn": function_arn })),
    )
    .await
}

/// `DisassociateLambdaFunction` on `instance_id`, with the function as the query parameter
/// the model binds it to.
async fn disassociate_function(
    router: &MultiServiceRouter,
    instance_id: &str,
    function_arn: &str,
) -> Answered {
    call(
        router,
        "connect",
        "DELETE",
        &format!(
            "/instance/{instance_id}/lambda-function?functionArn={}",
            function_arn.replace('%', "%25").replace(':', "%3A")
        ),
        None,
    )
    .await
}

/// The function ARNs `ListLambdaFunctions` reports for `instance_id` — what Amazon Connect
/// recorded, read through its own surface.
async fn listed_functions(router: &MultiServiceRouter, instance_id: &str) -> Vec<String> {
    let listed = call(
        router,
        "connect",
        "GET",
        &format!("/instance/{instance_id}/lambda-functions"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "ListLambdaFunctions: got {} {}",
        listed.status, listed.body
    );
    listed.body["LambdaFunctions"]
        .as_array()
        .unwrap_or_else(|| panic!("ListLambdaFunctions answers a list, got {}", listed.body))
        .iter()
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `Sid`s of `statements`, in sorted order.
fn statement_ids(statements: &[Value]) -> Vec<String> {
    let mut ids: Vec<String> = statements
        .iter()
        .map(|statement| statement["Sid"].as_str().unwrap_or_default().to_string())
        .collect();
    ids.sort();
    ids
}

/// RULE: a function Lambda holds is recorded on the instance and left granted every action
/// the service takes on it, one statement of its own policy each, scoped to both the owning
/// account and the instance's ARN — and each association's statements carry the identifier
/// Amazon Connect minted for that association, so two associations on two functions do not
/// collide.
#[tokio::test]
async fn an_allowed_function_is_granted_the_instances_invocation() {
    let (router, _engine) = build_router();
    let (instance_id, instance_arn) = create_instance(&router, "allows-a-function").await;

    let mut allowed: Vec<String> = Vec::new();
    let mut prefixes: Vec<String> = Vec::new();
    // (case, the function's name): more than one, so the grant follows the association rather
    // than the instance.
    let rows = [
        ("the first function", "flow-handler"),
        ("a second function of the same instance", "lookup-handler"),
    ];
    for (case, name) in rows {
        let function_arn = create_function(&router, name).await;
        // Nothing has granted anything on this function yet, so whatever the policy says
        // afterwards came from the association.
        assert!(
            policy_statements(&router, name).await.is_none(),
            "case {case:?}: a fresh function carries no policy"
        );

        let associated = associate_function(&router, &instance_id, &function_arn).await;
        assert_eq!(
            associated.status, 200,
            "case {case:?}: AssociateLambdaFunction got {} {}",
            associated.status, associated.body
        );

        allowed.push(function_arn.clone());
        allowed.sort();
        let listed = listed_functions(&router, &instance_id).await;
        assert_eq!(
            listed, allowed,
            "case {case:?}: expected {allowed:?}, got {listed:?}"
        );

        let statements = connect_statements(&router, name).await;
        assert_eq!(
            statements.len(),
            2,
            "case {case:?}: the association leaves one statement per granted action, got \
             {statements:?}"
        );
        let mut actions: Vec<Value> = statements
            .iter()
            .map(|statement| statement["Action"].clone())
            .collect();
        actions.sort_by_key(ToString::to_string);
        let mut expected_actions = vec![json!(INVOKE_ACTION), json!(GET_CONFIGURATION_ACTION)];
        expected_actions.sort_by_key(ToString::to_string);
        assert_eq!(
            actions, expected_actions,
            "case {case:?}: the actions granted, got {statements:?}"
        );
        // Every statement of the grant says the same thing about who may act and from where:
        // only the action it grants differs.
        let expected_condition = json!({
            "StringEquals": { "AWS:SourceAccount": ACCOUNT },
            "ArnLike": { "AWS:SourceArn": instance_arn },
        });
        for statement in &statements {
            assert_eq!(
                statement["Effect"],
                json!("Allow"),
                "case {case:?}: Effect, got {statement}"
            );
            assert_eq!(
                statement["Principal"],
                json!({ "Service": "connect.amazonaws.com" }),
                "case {case:?}: Principal, got {statement}"
            );
            assert_eq!(
                statement["Resource"],
                json!(function_arn),
                "case {case:?}: Resource, got {statement}"
            );
            assert_eq!(
                statement["Condition"],
                expected_condition,
                "case {case:?}: the grant is scoped to the instance AND its account, got \
                 {statement}"
            );
        }
        // Each statement is told from the other by the action it grants, and both carry the
        // one identifier Amazon Connect minted for this association.
        let ids = statement_ids(&statements);
        let mut prefixes_here: Vec<String> = ids
            .iter()
            .map(|id| {
                let (prefix, action) = id
                    .rsplit_once('-')
                    .unwrap_or_else(|| panic!("case {case:?}: a statement id names its action, got {id:?}"));
                assert!(
                    ["InvokeFunction", "GetFunctionConfiguration"].contains(&action),
                    "case {case:?}: a statement id names a granted action, got {id:?}"
                );
                prefix.to_string()
            })
            .collect();
        prefixes_here.dedup();
        assert_eq!(
            prefixes_here.len(),
            1,
            "case {case:?}: both statements carry one association's identifier, got {ids:?}"
        );
        let prefix = prefixes_here.remove(0);
        assert!(
            service_com_amazonaws_connect_amazonconnectservice::state::is_resource_id(&prefix),
            "case {case:?}: the identifier is one Amazon Connect minted, got {prefix:?}"
        );
        prefixes.push(prefix);
    }

    assert_ne!(
        prefixes[0], prefixes[1],
        "each association carries an identifier of its own, got {prefixes:?}"
    );
    // The first function's grant is still the whole grant: the second association wrote its
    // own statements rather than moving them.
    let first = connect_statements(&router, rows[0].1).await;
    assert_eq!(
        first.len(),
        2,
        "the first function keeps its whole grant, got {first:?}"
    );
}

/// RULE: a function Lambda states it does not hold is refused with the sentence Amazon
/// Connect states for a resource of ANOTHER service a request referenced, and nothing is
/// persisted — no record on the instance and no grant on anything.
#[tokio::test]
async fn an_absent_function_is_refused_and_nothing_is_persisted() {
    let (router, _engine) = build_router();
    let (instance_id, _) = create_instance(&router, "absent-function").await;

    // One function Lambda really holds, so the refusals below are about the ARN each row
    // names rather than about an emulator with no functions at all.
    const HELD: &str = "flow-handler";
    let held_arn = create_function(&router, HELD).await;

    let rows = [
        (
            "a function name Lambda holds nothing under",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:never-created"),
        ),
        (
            "a function of another Region",
            format!("arn:aws:lambda:eu-west-2:{ACCOUNT}:function:never-created"),
        ),
        (
            "a function of another account",
            format!("arn:aws:lambda:{REGION}:123456789012:function:never-created"),
        ),
        (
            "a published version of an absent function",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:never-created:4"),
        ),
        (
            "a name one character off the held function's",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:flow-handle"),
        ),
        (
            "a name the held function's is a prefix of",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:flow-handler-two"),
        ),
    ];
    for (case, function_arn) in rows {
        let refused = associate_function(&router, &instance_id, &function_arn).await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected HTTP 404 for {function_arn}, got {} {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code, "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {:?} {}",
            refused.error_code, refused.body
        );
        let actual = refused.body["Message"].as_str().unwrap_or_default();
        assert_eq!(
            actual, REFERENCED_RESOURCE_NOT_FOUND,
            "case {case:?}: expected {REFERENCED_RESOURCE_NOT_FOUND:?}, got {actual:?}"
        );

        let listed = listed_functions(&router, &instance_id).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: a refused associate records nothing, the instance holds {listed:?}"
        );
        assert!(
            policy_statements(&router, HELD).await.is_none(),
            "case {case:?}: a refused associate grants nothing on the function Lambda holds"
        );
    }

    // The same request against the function Lambda DOES hold is served: the rows above were
    // refused for the absent function, not for the shape of the request.
    let associated = associate_function(&router, &instance_id, &held_arn).await;
    assert_eq!(
        associated.status, 200,
        "the held function is allowed, got {} {}",
        associated.status, associated.body
    );
    assert_eq!(
        listed_functions(&router, &instance_id).await,
        vec![held_arn],
        "the served associate recorded its function"
    );
}

/// RULE: taking a function back off the instance takes back EVERY statement its grant wrote,
/// and only those — a grant written for another function is left standing, because each
/// statement carries the identifier of the association it was written for.
///
/// The rows span what the rule generalises over: which of the two functions an instance holds
/// is taken back first, so the removal follows the function it names.
#[tokio::test]
async fn taking_a_function_back_takes_its_whole_grant_back() {
    // (case, the function taken back first, the one left standing)
    let rows = [
        ("the flow handler first", "flow-handler", "lookup-handler"),
        ("the lookup handler first", "lookup-handler", "flow-handler"),
    ];
    for (case, removed_name, kept_name) in rows {
        let (router, _engine) = build_router();
        let (instance_id, _) = create_instance(&router, "takes-a-function-back").await;

        let mut arns = Vec::new();
        for name in [removed_name, kept_name] {
            let function_arn = create_function(&router, name).await;
            let associated = associate_function(&router, &instance_id, &function_arn).await;
            assert_eq!(
                associated.status, 200,
                "case {case:?}: AssociateLambdaFunction({name}) got {} {}",
                associated.status, associated.body
            );
            assert_eq!(
                connect_statements(&router, name).await.len(),
                2,
                "case {case:?}: {name} carries its whole grant"
            );
            arns.push(function_arn);
        }

        let removed = disassociate_function(&router, &instance_id, &arns[0]).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: DisassociateLambdaFunction got {} {}",
            removed.status, removed.body
        );
        let listed = listed_functions(&router, &instance_id).await;
        assert_eq!(
            listed,
            vec![arns[1].clone()],
            "case {case:?}: only the kept function is recorded, got {listed:?}"
        );
        let left = connect_statements(&router, removed_name).await;
        assert!(
            left.is_empty(),
            "case {case:?}: no grant of this service is left on {removed_name}, got {left:?}"
        );
        let kept = connect_statements(&router, kept_name).await;
        assert_eq!(
            kept.len(),
            2,
            "case {case:?}: the kept function keeps its whole grant, got {kept:?}"
        );

        // And the second removal leaves that function carrying no grant of this service
        // either.
        let removed = disassociate_function(&router, &instance_id, &arns[1]).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: DisassociateLambdaFunction({kept_name}) got {} {}",
            removed.status, removed.body
        );
        let left = connect_statements(&router, kept_name).await;
        assert!(
            left.is_empty(),
            "case {case:?}: no grant of this service is left on {kept_name}, got {left:?}"
        );
        assert!(
            listed_functions(&router, &instance_id).await.is_empty(),
            "case {case:?}: the instance records no function any more"
        );
    }
}
