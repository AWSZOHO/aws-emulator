// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH of the two constraint-violation report forms this service
//! answers a refused input in.
//!
//! The rule under test: which form a refusal is stated in is a property of the API SURFACE
//! the operation belongs to, not of the member, the binding or the constraint class. The
//! operations bound under this service's recommender resources state a clause that names the
//! member and the requirement and NO value — `Value at 'maxResults' failed to satisfy
//! constraint: Member must have value less than or equal to 100` — while every other
//! operation quotes the value the request carried in front of the member — `Value '101' at
//! 'maxResults' failed to satisfy constraint: …`. The envelope, the member paths and the
//! requirements are the same in both.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The domain the refusals are asked for, inside the modelled `name` charset so the refusal
/// under test is the only one.
const DOMAIN: &str = "formdom";

/// The error shape every refusal of an input is answered as.
const BAD_REQUEST: &str = "BadRequestException";

/// AWS's validation envelope over one clause.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause in the form that states NO value.
fn valueless(member: &str, requirement: &str) -> String {
    one_error(&format!(
        "Value at '{member}' failed to satisfy constraint: {requirement}"
    ))
}

/// The clause in the form that quotes the value the request carried.
fn quoting(value: &str, member: &str, requirement: &str) -> String {
    one_error(&format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: {requirement}"
    ))
}

/// One row: what the request is, and the sentence the refusal carries.
struct Row {
    case: String,
    method: &'static str,
    path: String,
    body: Option<Value>,
    message: String,
}

/// Drive every row and assert the status, the error shape and the whole sentence.
async fn refused(emulator: &Emulator, rows: Vec<Row>) {
    for row in rows {
        let (status, error_type, body) = emulator
            .send_parts(row.method, &row.path, row.body.clone())
            .await;
        assert_eq!(
            (status, error_code(&body), error_type.as_str()),
            (400, BAD_REQUEST, BAD_REQUEST),
            "case {:?} ({} {}): expected 400 {BAD_REQUEST}, got {status} {error_type:?} {body:?}",
            row.case,
            row.method,
            row.path
        );
        let stated = error_message(&body);
        assert_eq!(
            stated, row.message,
            "case {:?} ({} {}): expected the message {:?}, got {stated:?}",
            row.case, row.method, row.path, row.message
        );
    }
}

/// RULE: every operation of the recommender surface states its clause with no value, whatever
/// the member, the bound and the constraint class.
///
/// The rows span the recommender resources this service publishes and the members each binds:
/// `ListRecommenders$MaxResults` (`ListRecommendersRequestMaxResultsInteger`, `@range` 1..100),
/// `ListRecommenderSchemas$MaxResults` and `ListRecommenderFilters$MaxResults` (`maxSize100`,
/// 1..100), `ListRecommenderRecipes$MaxResults`
/// (`ListRecommenderRecipesRequestMaxResultsInteger`, 10..100, a FLOOR of its own and a path
/// outside any domain), `GetRecommender$TrainingMetricsCount`
/// (`GetRecommenderRequestTrainingMetricsCountInteger`, 0..5) and the `DomainName` label every
/// domain-scoped one carries (`name`, `@pattern ^[a-zA-Z0-9_-]+$`), per
/// `smithy_query(query="operation", operation="ListRecommenders,ListRecommenderSchemas,
/// ListRecommenderFilters,ListRecommenderRecipes,GetRecommender")`. Each range is broken one
/// past the bound under test.
#[tokio::test]
async fn a_refusal_on_the_recommender_surface_states_no_value() {
    let emulator = Emulator::new();
    emulator.create_domain(DOMAIN, 90).await;

    let mut rows = Vec::new();
    // The page size every recommender listing scoped to a domain publishes, on each bound.
    for (bound, submitted, requirement) in [
        ("below the floor", "0", "Member must have value greater than or equal to 1"),
        ("above the ceiling", "101", "Member must have value less than or equal to 100"),
        ("negative", "-7", "Member must have value greater than or equal to 1"),
    ] {
        for resource in ["recommenders", "recommender-schemas", "recommender-filters"] {
            rows.push(Row {
                case: format!("a page size {bound} on the {resource}"),
                method: "GET",
                path: format!("/domains/{DOMAIN}/{resource}?max-results={submitted}"),
                body: None,
                message: valueless("maxResults", requirement),
            });
        }
    }
    // The recipes catalogue, whose page size has a floor of its own and whose path is not
    // scoped to a domain at all.
    for (bound, submitted, requirement) in [
        ("below its own floor", "9", "Member must have value greater than or equal to 10"),
        ("above the ceiling", "101", "Member must have value less than or equal to 100"),
    ] {
        rows.push(Row {
            case: format!("a page size {bound} on the recipes catalogue"),
            method: "GET",
            path: format!("/recommender-recipes?max-results={submitted}"),
            body: None,
            message: valueless("maxResults", requirement),
        });
    }
    // Another member entirely, on the read of one recommender.
    for (bound, submitted, requirement) in [
        ("below the floor", "-1", "Member must have value greater than or equal to 0"),
        ("above the ceiling", "6", "Member must have value less than or equal to 5"),
    ] {
        rows.push(Row {
            case: format!("a training-metrics count {bound}"),
            method: "GET",
            path: format!(
                "/domains/{DOMAIN}/recommenders/Recdr?training-metrics-count={submitted}"
            ),
            body: None,
            message: valueless("trainingMetricsCount", requirement),
        });
    }
    // Another constraint class, on the label the surface is reached under: the form is the
    // operation's, not the class's.
    for submitted in ["not.a.domain", "dom~ain"] {
        rows.push(Row {
            case: format!("a domain name outside its pattern: {submitted:?}"),
            method: "GET",
            path: format!("/domains/{submitted}/recommenders"),
            body: None,
            message: valueless(
                "domainName",
                "Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$",
            ),
        });
    }

    refused(&emulator, rows).await;
}

/// RULE, the other form: every operation of this service's OTHER surfaces quotes the value
/// the request carried, so the withholding above is keyed on the surface and nothing else.
///
/// The rows carry the same two constraint classes, the same two bindings and the same two
/// members where the model shares them: `ListDomains$MaxResults` and
/// `ListIdentityResolutionJobs$MaxResults` (`maxSize100`, `@range` 1..100, the same
/// `maxResults` the recommender listings above bind),
/// `CreateDomain`/`UpdateDomain$DefaultExpirationDays` (`expirationDaysInteger`, 1..1098) and
/// `SearchProfiles$DomainName` (`name`, `@pattern ^[a-zA-Z0-9_-]+$`), per
/// `smithy_query(query="operation", operation="ListDomains,ListIdentityResolutionJobs,
/// CreateDomain,UpdateDomain,SearchProfiles")`.
#[tokio::test]
async fn a_refusal_off_the_recommender_surface_quotes_the_value() {
    let emulator = Emulator::new();
    emulator.create_domain(DOMAIN, 90).await;

    let mut rows = Vec::new();
    for (bound, submitted, requirement) in [
        ("below the floor", "0", "Member must have value greater than or equal to 1"),
        ("above the ceiling", "101", "Member must have value less than or equal to 100"),
        ("negative", "-7", "Member must have value greater than or equal to 1"),
    ] {
        rows.push(Row {
            case: format!("a page size {bound} on the domains listing"),
            method: "GET",
            path: format!("/domains?max-results={submitted}"),
            body: None,
            message: quoting(submitted, "maxResults", requirement),
        });
        rows.push(Row {
            case: format!("a page size {bound} on the identity-resolution jobs"),
            method: "GET",
            path: format!("/domains/{DOMAIN}/identity-resolution-jobs?max-results={submitted}"),
            body: None,
            message: quoting(submitted, "maxResults", requirement),
        });
    }
    // The same class on a BODY member, on the create and the update that share the bound.
    for (bound, submitted, requirement) in [
        ("below the floor", 0, "Member must have value greater than or equal to 1"),
        ("above the ceiling", 1099, "Member must have value less than or equal to 1098"),
    ] {
        let message = quoting(&submitted.to_string(), "defaultExpirationDays", requirement);
        rows.push(Row {
            case: format!("a retention {bound} on the create"),
            method: "POST",
            path: "/domains/otherformdom".to_string(),
            body: Some(json!({ "DefaultExpirationDays": submitted })),
            message: message.clone(),
        });
        rows.push(Row {
            case: format!("a retention {bound} on the update"),
            method: "PUT",
            path: format!("/domains/{DOMAIN}"),
            body: Some(json!({ "DefaultExpirationDays": submitted })),
            message,
        });
    }
    // The pattern class on the same label the recommender rows break.
    for submitted in ["not.a.domain", "dom~ain"] {
        rows.push(Row {
            case: format!("a domain name outside its pattern: {submitted:?}"),
            method: "POST",
            path: format!("/domains/{submitted}/profiles/search"),
            body: Some(json!({ "KeyName": "_account", "Values": ["1"] })),
            message: quoting(
                submitted,
                "domainName",
                "Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$",
            ),
        });
    }

    refused(&emulator, rows).await;
}
