// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the IAM role ARN a DATA SOURCE carries: the surface this service
//! holds it to, and the fact that it is judged before any resource the request names is
//! resolved.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`];
//! this suite adds no second copy of it.
//!
//! The rules under test, each over a SET of inputs rather than one recorded call:
//!
//! 1. a data source's role ARN is held to the surface this API publishes for one — the
//!    length bounds and the whole-value grammar `DirectQueryDataSourceRoleArn` declares
//!    (`smithy_query(query="shape",shape="DirectQueryDataSourceRoleArn")`) — on EVERY
//!    operation that takes one, whichever branch of the data-source type union carries it,
//!    and whatever shape the branch's own member targets;
//! 2. that judgement happens BEFORE the domain, the data source or anything else the request
//!    names is resolved, so a request carrying a role ARN outside the surface is answered
//!    about the ARN whether or not the resource it names exists;
//! 3. the two answers are told apart by the VALUE: a value that cannot be read as the ARN of
//!    an IAM role at all is the service's one fixed sentence with no constraint report beside
//!    it, while a role ARN outside the published surface earns the constraint report naming
//!    the member — one clause per requirement it breaks, each quoting the ARN as sent;
//! 4. a role ARN the surface admits is passed on, so the request is answered by what it asked
//!    for rather than by its role.

use serde_json::{json, Value};

use super::constraint_refusal_messages::{clause, message, report};
use super::domain_lifecycle::{
    create_baseline, error_code, Emulator, PREFIX, RECORDED_NOT_FOUND_STATUS,
};

/// A domain this account does NOT hold, so a request naming it can only be answered about
/// the resource — unless the role ARN is judged first.
const ABSENT_DOMAIN: &str = "role-arn-absent-domain";

/// A domain this account DOES hold, so the same request differs from the row above in one
/// thing only: whether the resource the request names exists.
const HELD_DOMAIN: &str = "role-arn-held-domain";

/// A role ARN the published surface admits: inside the bounds and within the grammar.
const ADMITTED_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/OpenSearchDirectQuery";

/// The clause every refusal below states its length ceiling with, as the published bound
/// (`DirectQueryDataSourceRoleArn` `@length(min: 32, max: 200)`) names it.
const CEILING: &str = "Member must have length less than or equal to 200";

/// The clause every refusal below quotes the published grammar with: the expression the API
/// publishes for a role ARN, as the model writes it.
fn expression() -> String {
    "Member must satisfy regular expression pattern: ^arn:aws[a-zA-Z-]*:iam::\\d{12}:role\
     (\\/service-role)?\\/[A-Za-z0-9+=,.@\\-_]{1,64}$"
        .to_owned()
}

/// A role ARN whose role NAME is `segments` repeated path segments: a readable IAM role ARN
/// the grammar refuses, and one the ceiling refuses too once the repetitions pass it.
fn pathed_role_arn(segments: usize) -> String {
    format!(
        "arn:aws:iam::000000000000:role/{}",
        "probe-role/".repeat(segments)
    )
}

/// `DataSourceType` naming the S3 Glue Data Catalog under `role_arn`.
fn s3_glue(role_arn: &str) -> Value {
    json!({ "S3GlueDataCatalog": { "RoleArn": role_arn } })
}

/// `DirectQueryDataSourceType` naming CloudWatch Logs under `role_arn`.
fn cloud_watch(role_arn: &str) -> Value {
    json!({ "CloudWatchLog": { "RoleArn": role_arn } })
}

/// `DirectQueryDataSourceType` naming Security Lake under `role_arn`.
fn security_lake(role_arn: &str) -> Value {
    json!({ "SecurityLake": { "RoleArn": role_arn } })
}

/// Every operation that takes a data source's role ARN, as (case, method, URI, a body
/// carrying `role_arn`, the member path a clause about it is stated at).
///
/// The `domain` a row addresses is the one the caller names: a domain this account holds and
/// one it does not are both passed through here, so one table states the rule for both.
fn takers(domain: &str, role_arn: &str) -> Vec<(&'static str, &'static str, String, Value, String)> {
    vec![
        (
            "AddDataSource",
            "POST",
            format!("{PREFIX}/opensearch/domain/{domain}/dataSource"),
            json!({ "Name": "probe_source", "DataSourceType": s3_glue(role_arn) }),
            "dataSourceType.s3GlueDataCatalog.roleArn".to_owned(),
        ),
        (
            "UpdateDataSource",
            "PUT",
            format!("{PREFIX}/opensearch/domain/{domain}/dataSource/probe_source"),
            json!({ "DataSourceType": s3_glue(role_arn) }),
            "dataSourceType.s3GlueDataCatalog.roleArn".to_owned(),
        ),
        (
            "AddDirectQueryDataSource",
            "POST",
            format!("{PREFIX}/opensearch/directQueryDataSource"),
            json!({
                "DataSourceName": "probe_source",
                "DataSourceType": cloud_watch(role_arn),
                "OpenSearchArns": [format!("arn:aws:es:us-east-1:000000000000:domain/{domain}")],
            }),
            "dataSourceType.cloudWatchLog.roleArn".to_owned(),
        ),
        (
            "UpdateDirectQueryDataSource",
            "PUT",
            format!("{PREFIX}/opensearch/directQueryDataSource/probe_source"),
            json!({
                "DataSourceType": security_lake(role_arn),
                "OpenSearchArns": [format!("arn:aws:es:us-east-1:000000000000:domain/{domain}")],
            }),
            "dataSourceType.securityLake.roleArn".to_owned(),
        ),
    ]
}

/// RULES 1, 2 and 3: a role ARN outside the published surface is refused with the constraint
/// report naming its member, on every operation that takes one and whether or not the domain
/// the request names exists.
#[tokio::test]
async fn a_role_arn_outside_the_published_surface_is_refused_before_the_lookup() {
    let emulator = Emulator::new();
    create_baseline(&emulator, HELD_DOMAIN).await;

    // (case, the ARN sent, the requirements the report states in order). The rows differ in
    // WHICH requirements one value breaks and in how far past the bound it reaches.
    let values: Vec<(&str, String, Vec<String>)> = vec![
        (
            "a role name the grammar refuses, inside the bound",
            pathed_role_arn(2),
            vec![expression()],
        ),
        (
            "a role ARN just past the published ceiling",
            pathed_role_arn(16),
            vec![expression(), CEILING.to_owned()],
        ),
        (
            "a role ARN far past it, longer than a clause echoes by default",
            pathed_role_arn(40),
            vec![expression(), CEILING.to_owned()],
        ),
        (
            "a role name outside the character class the grammar admits",
            "arn:aws:iam::000000000000:role/probe role".to_owned(),
            vec![expression()],
        ),
        (
            "a role name longer than the grammar admits",
            format!("arn:aws:iam::000000000000:role/{}", "r".repeat(65)),
            vec![expression()],
        ),
    ];

    for (case, role_arn, requirements) in values {
        for domain in [ABSENT_DOMAIN, HELD_DOMAIN] {
            for (operation, method, uri, body, path) in takers(domain, &role_arn) {
                let case = format!("{operation}({case}, domain {domain})");
                let answer = emulator.call(method, &uri, Some(body)).await;
                assert_eq!(
                    answer.status, 400,
                    "case {case}: expected 400, got {} with {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    error_code(&answer),
                    "ValidationException",
                    "case {case}: expected ValidationException, got {:?}",
                    answer.body
                );
                let clauses: Vec<String> = requirements
                    .iter()
                    .map(|requirement| clause(&role_arn, &path, requirement))
                    .collect();
                let expected = report(&clauses);
                let stated = message(&answer, &case);
                assert_eq!(
                    stated, expected,
                    "case {case}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }
}

/// RULE 3's other half: a value that cannot be read as the ARN of an IAM role at all is
/// answered with the service's one fixed sentence and no constraint report, on every
/// operation that takes one.
#[tokio::test]
async fn a_value_that_is_no_role_arn_is_answered_with_the_fixed_sentence() {
    let emulator = Emulator::new();

    // The rows differ in WHY the value is no IAM role ARN: a field missing, the wrong
    // vendor, the wrong resource type, and no ARN at all.
    let values = [
        ("no account field", "arn:aws:iam::role/probe-role-and-more"),
        (
            "an IAM user rather than a role",
            "arn:aws:iam::000000000000:user/probe-role",
        ),
        (
            "another vendor's resource",
            "arn:aws:es:us-east-1:000000000000:domain/probe-role",
        ),
        ("no ARN at all", "probe-role-not-an-arn-at-all-whatsoever"),
    ];

    for (case, role_arn) in values {
        for (operation, method, uri, body, _) in takers(ABSENT_DOMAIN, role_arn) {
            let case = format!("{operation}({case})");
            let answer = emulator.call(method, &uri, Some(body)).await;
            assert_eq!(
                answer.status, 400,
                "case {case}: expected 400, got {} with {:?}",
                answer.status, answer.body
            );
            let expected = format!("Invalid Role Arn : {role_arn}");
            let stated = message(&answer, &case);
            assert_eq!(
                stated, expected,
                "case {case}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE 4: a role ARN the surface admits is passed on, so the request is answered by the
/// resource it named — a domain this account does not hold is the missing-resource refusal,
/// and nothing about the role is stated.
#[tokio::test]
async fn a_role_arn_the_surface_admits_reaches_the_operation() {
    let emulator = Emulator::new();

    // Both forms the grammar admits: a plain role name, and one on the service-role path.
    for role_arn in [
        ADMITTED_ROLE_ARN,
        "arn:aws:iam::000000000000:role/service-role/OpenSearchProbeRole",
    ] {
        let (operation, method, uri, body, _) = takers(ABSENT_DOMAIN, role_arn)
            .into_iter()
            .next()
            .expect("the table names the domain data source create first");
        let case = format!("{operation}({role_arn})");
        let answer = emulator.call(method, &uri, Some(body)).await;
        assert_eq!(
            answer.status, RECORDED_NOT_FOUND_STATUS,
            "case {case}: expected the missing-domain refusal, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            error_code(&answer),
            "ResourceNotFoundException",
            "case {case}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
        let stated = message(&answer, &case);
        assert!(
            !stated.contains("Role Arn") && !stated.contains("roleArn"),
            "case {case}: an admitted role ARN earns no clause, got {stated:?}"
        );
    }
}
