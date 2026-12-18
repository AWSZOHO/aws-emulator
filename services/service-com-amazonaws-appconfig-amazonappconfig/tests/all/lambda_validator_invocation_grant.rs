// SPDX-License-Identifier: CC0-1.0

//! AppConfig invokes a `LAMBDA` validator's function as its OWN service principal, so the
//! function's resource-based policy decides whether the check happens at all.
//!
//! The rule under test: a validator "provides a syntactic or semantic check to ensure the
//! configuration that you want to deploy functions as intended … the configuration
//! deployment or update can only proceed when the configuration data is valid"
//! (`smithy_query(query="doc",shape="Validator")`), and for a `LAMBDA` validator that check
//! is an invocation AppConfig makes for the account, as `appconfig.amazonaws.com`. Nothing of
//! the caller's own permissions reaches it, so the grant has to come from the FUNCTION's own
//! resource-based policy — the document `lambda:AddPermission` writes. A function whose
//! policy grants that principal no `lambda:InvokeFunction` on it, and a `Content` naming no
//! function of the account at all, are both functions AppConfig cannot invoke: the
//! configuration is never checked, so the call the validator gates is refused with
//! `BadRequestException` / HTTP 400
//! (`smithy_query(query="operation",operation="StartDeployment,ValidateConfiguration")`)
//! rather than reported validated. The `Message` is the fixed text AppConfig states around
//! the function it called, then the clause of the class the invocation failed in — here the
//! permission the account has not granted, naming the service principal the grant has to be
//! made to.
//!
//! Both calls a profile's validators gate go through the one evaluation seam, so every row
//! below is read through `StartDeployment` AND through `ValidateConfiguration`, and a refused
//! deployment is asserted to leave no record. The rows differ along what the function's
//! policy says: no policy at all, a grant to another service principal, a grant of another
//! Lambda action, a grant scoped to another account, the documented grant, a grant of every
//! Lambda action, and a grant scoped to this account — because the decision is the policy's,
//! not the presence of one.

use serde_json::{json, Value};

use crate::appconfig_workflow::{create_application, create_environment, Answer};
use crate::configuration_profile_validators::{
    assert_cannot_invoke, deployment_numbers, emulator, given_profile, given_strategy,
    given_version, lambda, start_deployment, validate_configuration, validator,
};
use crate::deployment_tick_directive::given_ungranted_function;

/// The configuration document the validator below finds compliant, which every row deploys:
/// what is under test is the permission to run the check, so the verdict the check would give
/// is the same in every row.
const COMPLIANT: &[u8] = br#"{"compliant":true}"#;

/// A validator function that reads the candidate configuration it was handed and returns for
/// a document it finds compliant — the check AppConfig may or may not be allowed to run.
const VALIDATOR_SOURCE: &str = "import base64\n\
                                import json\n\
                                \n\
                                \n\
                                def lambda_handler(event, context):\n\
                                \x20   document = json.loads(base64.b64decode(event[\"content\"]))\n\
                                \x20   if document.get(\"compliant\") is True:\n\
                                \x20       return None\n\
                                \x20   raise RuntimeError(\"the configuration is not compliant\")\n";

/// Another account than this emulator's, for a grant scoped away from the one AppConfig
/// invokes for.
const ANOTHER_ACCOUNT: &str = "210987654321";

/// The statement a row's `AddPermission` writes on its function, or `None` for a function
/// left carrying no policy at all.
struct Grant {
    /// The principal the grant is made to.
    principal: &'static str,
    /// The action the grant is of.
    action: &'static str,
    /// The account the grant is scoped to, when the row scopes it.
    source_account: Option<String>,
}

/// Grant `grant` on `function` through `lambda:AddPermission`, the call an account makes to
/// let another principal invoke its function.
async fn add_permission(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    function: &str,
    grant: &Grant,
) {
    let mut body = json!({
        "StatementId": "validator-grant",
        "Action": grant.action,
        "Principal": grant.principal,
    });
    if let Some(account) = &grant.source_account {
        body["SourceAccount"] = Value::from(account.as_str());
    }
    let granted = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{function}/policy"),
        &body,
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "case {case:?}: AddPermission answered {} / {}",
        granted.status,
        String::from_utf8_lossy(&granted.body)
    );
}

/// Assert `answer` is the modelled empty 204 of a configuration every validator passed.
fn assert_validated(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        204,
        "case {case:?}: expected the modelled 204, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
}

/// RULE: the function's own resource-based policy decides whether AppConfig may run the
/// `LAMBDA` check, and a check it may not run refuses both calls the validator gates with
/// AppConfig's invoke-permission refusal naming the function.
#[tokio::test]
async fn a_validator_function_decides_the_check_by_its_own_resource_policy() {
    let (router, engine) = emulator();
    let application = create_application(&router, "validator-grants").await;
    let strategy = given_strategy(&router, "validator-grants-instant").await;
    let account = engine::emulator_account_id().to_string();

    // (case, the statement the account wrote on the function, whether AppConfig may invoke
    // it)
    let rows: Vec<(&str, Option<Grant>, bool)> = vec![
        ("no policy at all", None, false),
        (
            "a grant to another service principal",
            Some(Grant {
                principal: "config.amazonaws.com",
                action: "lambda:InvokeFunction",
                source_account: None,
            }),
            false,
        ),
        (
            "a grant of another Lambda action",
            Some(Grant {
                principal: "appconfig.amazonaws.com",
                action: "lambda:GetFunction",
                source_account: None,
            }),
            false,
        ),
        (
            "a grant scoped to another account",
            Some(Grant {
                principal: "appconfig.amazonaws.com",
                action: "lambda:InvokeFunction",
                source_account: Some(ANOTHER_ACCOUNT.to_string()),
            }),
            false,
        ),
        (
            "the documented grant",
            Some(Grant {
                principal: "appconfig.amazonaws.com",
                action: "lambda:InvokeFunction",
                source_account: None,
            }),
            true,
        ),
        (
            "a grant of every Lambda action",
            Some(Grant {
                principal: "appconfig.amazonaws.com",
                action: "lambda:*",
                source_account: None,
            }),
            true,
        ),
        (
            "a grant scoped to this account",
            Some(Grant {
                principal: "appconfig.amazonaws.com",
                action: "lambda:InvokeFunction",
                source_account: Some(account.clone()),
            }),
            true,
        ),
    ];

    for (index, (case, grant, may_invoke)) in rows.into_iter().enumerate() {
        // One function per row, because a policy is written on the function: the rows differ
        // along what that document says.
        let function = given_ungranted_function(
            &router,
            &engine,
            case,
            &format!("grant-validator-{index}"),
            VALIDATOR_SOURCE,
        )
        .await;
        if let Some(grant) = &grant {
            add_permission(&router, case, &function, grant).await;
        }
        let profile = given_profile(
            &router,
            &application,
            &format!("granted-{index}"),
            &[validator("LAMBDA", &function)],
        )
        .await;
        let version = given_version(&router, &application, &profile, case, COMPLIANT).await;
        let environment =
            create_environment(&router, &application, &format!("grant-env-{index}")).await;

        let started = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version,
        )
        .await;
        let reported = validate_configuration(&router, &application, &profile, &version).await;
        if may_invoke {
            assert_eq!(
                started.status,
                201,
                "case {case:?}: the account granted AppConfig the invocation, so the check runs \
                 and the deployment proceeds, got {} / {}",
                started.status,
                String::from_utf8_lossy(&started.body)
            );
            assert_validated(case, &reported);
            assert_eq!(
                deployment_numbers(&router, &application, &environment).await,
                vec![1],
                "case {case:?}: the deployment that proceeded belongs in the history"
            );
        } else {
            assert_cannot_invoke(case, &started, &function);
            assert_cannot_invoke(case, &reported, &function);
            assert!(
                deployment_numbers(&router, &application, &environment)
                    .await
                    .is_empty(),
                "case {case:?}: a refused deployment leaves no record, got {:?}",
                deployment_numbers(&router, &application, &environment).await
            );
        }
    }
}

/// RULE: a `Content` naming no function of this account is a function AppConfig cannot
/// invoke, so it earns the same invoke-permission refusal as one whose policy withholds the
/// grant — rather than the Lambda not-found the invocation would have answered.
///
/// The rows differ along the name the absent function is addressed by: a plain name, one
/// carrying the separators a function name admits, and one of another Region — because what
/// the refusal reports is the value the profile stored.
#[tokio::test]
async fn a_validator_naming_a_function_nothing_created_is_refused_for_the_permission() {
    let (router, _engine) = emulator();
    let application = create_application(&router, "absent-validators").await;
    let strategy = given_strategy(&router, "absent-validators-instant").await;
    let account = engine::emulator_account_id();

    for (index, (case, function)) in [
        (
            "a function nothing created",
            format!("arn:aws:lambda:us-east-1:{account}:function:nobody-created-me"),
        ),
        (
            "a name carrying the separators a function name admits",
            format!("arn:aws:lambda:us-east-1:{account}:function:team_platform-validator.v2"),
        ),
        (
            "a function of another Region",
            format!("arn:aws:lambda:eu-west-1:{account}:function:nobody-created-me-either"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let profile = given_profile(
            &router,
            &application,
            &format!("absent-{index}"),
            &[validator("LAMBDA", &function)],
        )
        .await;
        let version = given_version(&router, &application, &profile, case, COMPLIANT).await;
        let environment =
            create_environment(&router, &application, &format!("absent-env-{index}")).await;

        let started = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version,
        )
        .await;
        assert_cannot_invoke(case, &started, &function);
        let reported = validate_configuration(&router, &application, &profile, &version).await;
        assert_cannot_invoke(case, &reported, &function);
        assert!(
            deployment_numbers(&router, &application, &environment)
                .await
                .is_empty(),
            "case {case:?}: a refused deployment leaves no record"
        );
    }
}
