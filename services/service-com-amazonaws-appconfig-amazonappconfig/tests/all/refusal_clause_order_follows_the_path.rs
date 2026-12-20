// SPDX-License-Identifier: CC0-1.0

//! The ORDER AppConfig states the clauses of ONE refusal in when more than one member bound
//! to the request's URI PATH broke a constraint.
//!
//! RULE: a request breaking the constraints of several members the URI path carries is
//! refused with those members' clauses stated from the DEEPEST path member outward — the
//! reverse of the order the `@http` URI pattern binds them — whichever operation was called
//! and whichever path members broke their constraints. A clause of a member the path does not
//! carry (a body member, a query parameter, a header) stays where the validating walk
//! reported it, and nothing about any clause changes: the status (400), the modelled code
//! (`BadRequestException`), the member path, the echoed value and the requirement are what a
//! refusal naming ONE member already states.
//!
//! The rows span what the rule generalises over: how many path members one request breaks
//! (one, two, three), which members they are and how deep the pattern binds them, the maximum
//! each member's own shape declares (64 and 128, so the clauses cannot be told apart by their
//! bound alone), the method and the operation behind it (a read, a list, a create, an update,
//! and the deprecated configuration read whose three path members are a different family of
//! names), and a request that breaks a BODY member's constraint beside two path members'.
//! Every maximum is the model's own, read with `smithy_query` and named per row.

use serde_json::{json, Value};

use crate::appconfig_workflow::{json_call, router, Answer};

/// One clause of the refusal envelope: the member path it names, the value it echoes and the
/// `@length` maximum it states.
struct Clause {
    member: &'static str,
    value: String,
    max: usize,
}

/// A value exactly `length` characters long opening with `prefix`, so every clause's echo
/// names the member its value was sent for. The recordings fill such a value with one
/// repeated character; that filler is not part of the rule, so the rows do not use it.
fn over_length(prefix: &str, length: usize) -> String {
    let mut value = format!("{prefix}-");
    while value.chars().count() < length {
        value.push('x');
    }
    value
}

/// The clause AppConfig states for one value over its member's `@length` maximum.
fn clause(clause: &Clause) -> String {
    format!(
        "Value '{}' at '{}' failed to satisfy constraint: Member must have length less than \
         or equal to {}",
        clause.value, clause.member, clause.max
    )
}

/// The whole message `clauses` make up, in the order they are given: the framework's own
/// envelope, which counts the clauses and joins them with `; `.
fn envelope(clauses: &[Clause]) -> String {
    let stated: Vec<String> = clauses.iter().map(clause).collect();
    match stated.len() {
        1 => format!("1 validation error detected: {}", stated[0]),
        n => format!("{n} validation errors detected: {}", stated.join("; ")),
    }
}

/// One request breaking the constraints of members the request carries, and the clauses its
/// refusal must state, in the order it must state them.
struct Refused {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    clauses: Vec<Clause>,
}

/// Every refusal states the path members' clauses deepest-member-first, however many of them
/// one request broke and whichever operation it called.
#[tokio::test]
async fn a_refusal_states_the_deeper_path_member_first() {
    let router = router();

    // `smithy_query(query="operation", operation="GetDeployment,ListDeployments,\
    // StartDeployment,UpdateConfigurationProfile,GetHostedConfigurationVersion,\
    // ListHostedConfigurationVersions,GetConfiguration")`: `ApplicationId`, `EnvironmentId`
    // and `GetConfiguration`'s three members target shapes with `@length` 1..64, while
    // `ConfigurationProfileId` targets `LongName`, 1..128.
    const NAME_MAX: usize = 64;
    const LONG_NAME_MAX: usize = 128;

    let application = over_length("app", NAME_MAX + 1);
    let environment = over_length("env", NAME_MAX + 1);
    let profile = over_length("profile", LONG_NAME_MAX + 1);
    let configuration = over_length("configuration", NAME_MAX + 1);
    // The one strategy every account holds, so the create row's body breaks nothing of its
    // own: `AppConfig.AllAtOnce` satisfies `DeploymentStrategyId`'s `@pattern`.
    let deployment_body = json!({
        "DeploymentStrategyId": "AppConfig.AllAtOnce",
        "ConfigurationProfileId": "abcd123",
        "ConfigurationVersion": "1",
    });

    let environment_clause = || Clause {
        member: "environmentId",
        value: environment.clone(),
        max: NAME_MAX,
    };
    let application_clause = || Clause {
        member: "applicationId",
        value: application.clone(),
        max: NAME_MAX,
    };
    let profile_clause = || Clause {
        member: "configurationProfileId",
        value: profile.clone(),
        max: LONG_NAME_MAX,
    };

    let rows: Vec<Refused> = vec![
        Refused {
            case: "GetDeployment: the environment is bound inside the application",
            method: "GET",
            uri: format!(
                "/applications/{application}/environments/{environment}/deployments/1"
            ),
            body: Value::Null,
            clauses: vec![environment_clause(), application_clause()],
        },
        Refused {
            case: "ListDeployments: the same pair on a list",
            method: "GET",
            uri: format!("/applications/{application}/environments/{environment}/deployments"),
            body: Value::Null,
            clauses: vec![environment_clause(), application_clause()],
        },
        Refused {
            case: "StartDeployment: the same pair on a create",
            method: "POST",
            uri: format!("/applications/{application}/environments/{environment}/deployments"),
            body: deployment_body.clone(),
            clauses: vec![environment_clause(), application_clause()],
        },
        Refused {
            case: "UpdateConfigurationProfile: a deeper member whose own maximum is larger",
            method: "PATCH",
            uri: format!("/applications/{application}/configurationprofiles/{profile}"),
            body: json!({ "Description": "unchanged" }),
            clauses: vec![profile_clause(), application_clause()],
        },
        Refused {
            case: "GetHostedConfigurationVersion: the profile under a third path member",
            method: "GET",
            uri: format!(
                "/applications/{application}/configurationprofiles/{profile}\
                 /hostedconfigurationversions/1"
            ),
            body: Value::Null,
            clauses: vec![profile_clause(), application_clause()],
        },
        Refused {
            case: "ListHostedConfigurationVersions: the same pair on a list",
            method: "GET",
            uri: format!(
                "/applications/{application}/configurationprofiles/{profile}\
                 /hostedconfigurationversions"
            ),
            body: Value::Null,
            clauses: vec![profile_clause(), application_clause()],
        },
        Refused {
            case: "GetConfiguration: three path members at once",
            method: "GET",
            uri: format!(
                "/applications/{application}/environments/{environment}/configurations/\
                 {configuration}?client_id=reader"
            ),
            body: Value::Null,
            clauses: vec![
                Clause {
                    member: "configuration",
                    value: configuration.clone(),
                    max: NAME_MAX,
                },
                Clause {
                    member: "environment",
                    value: environment.clone(),
                    max: NAME_MAX,
                },
                Clause {
                    member: "application",
                    value: application.clone(),
                    max: NAME_MAX,
                },
            ],
        },
        Refused {
            case: "StartDeployment: a body member's clause stays where the walk reported it",
            method: "POST",
            uri: format!("/applications/{application}/environments/{environment}/deployments"),
            body: json!({
                "DeploymentStrategyId": "AppConfig.AllAtOnce",
                "ConfigurationProfileId": profile.clone(),
                "ConfigurationVersion": "1",
            }),
            clauses: vec![
                environment_clause(),
                application_clause(),
                profile_clause(),
            ],
        },
        Refused {
            case: "GetDeployment: one path member alone, which is one clause and no order",
            method: "GET",
            uri: format!("/applications/{application}/environments/prod/deployments/1"),
            body: Value::Null,
            clauses: vec![application_clause()],
        },
    ];

    for row in &rows {
        let answer = json_call(&router, row.method, &row.uri, &row.body).await;
        let case = row.case;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {:?}",
            answer.error_code()
        );
        let expected = envelope(&row.clauses);
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the message {expected:?}, got {actual:?}"
        );
    }
}

/// The refusal's message, in the member this service's model declares for it.
fn message_of(answer: &Answer) -> Option<String> {
    answer.string("Message")
}
