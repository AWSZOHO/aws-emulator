// SPDX-License-Identifier: CC0-1.0

//! What the customer-managed RUNTIME family REFUSES, and in whose words.
//!
//! Three rules, each over a set of inputs rather than the one case a report cites:
//!
//! 1. a member that breaks SEVERAL of its modelled constraints is refused with ONE
//!    aggregated message, and a member that broke both its `@pattern` and its `@length`
//!    states the PATTERN clause ahead of the LENGTH clause. The envelope and the clause text
//!    are AWS's (`N validation error(s) detected: `, then
//!    `Value '<value>' at '<member>' failed to satisfy constraint: <requirement>` joined by
//!    `; `), with the expression quoted as the service publishes it — without the `^` / `$`
//!    the model writes to demand a whole-string match;
//! 2. a `RuntimeLifecycleDate` — "a UTC calendar date, yyyy-mm-dd"
//!    (`smithy_query(query="shape",shape="RuntimeLifecycleDate")`) — is refused unless it
//!    names a day of the calendar. The shape's `@pattern` (`^\d{4}-\d{2}-\d{2}$`) admits
//!    digit strings that name none, so the day itself is a check of the service's, answered
//!    `400 InvalidParameterValueException` before any state is written;
//! 3. a `NextToken` is resumed at only when the service ISSUED it for that same listing; any
//!    other value is refused `400 InvalidParameterValueException` rather than read as a
//!    cursor into some other position.
//!
//! Every case goes through the router, so each one exercises routing, the boundary walk or
//! the handler, and serialization — the same path a client takes. The harness is the
//! connector suite's ([`crate::network_connector_lifecycle`]), as the rest of this crate's
//! suites use it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::network_connector_lifecycle::{at, call, emulator, text, Answer};

/// The URI prefix every customer-managed runtime operation is bound under.
const PREFIX: &str = "/2026-10-01/runtimes";

/// The expression `RuntimeName` declares, as a clause publishes it: the model writes
/// `^[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]$` and the anchors demanding a whole-string match
/// are the service's way of saying so, not part of the character grammar it advertises
/// (`smithy_query(query="shape",shape="RuntimeName")`).
const RUNTIME_NAME_PATTERN: &str = r"[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]";

/// The same for `RuntimeIdentifier`, which admits the runtime's ARN ahead of its name
/// (`smithy_query(query="shape",shape="RuntimeIdentifier")`).
const RUNTIME_IDENTIFIER_PATTERN: &str = r"(arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:runtime/)?[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]";

/// The longest `RuntimeName` the model admits (`@length(min: 2, max: 128)`).
const MAX_RUNTIME_NAME: usize = 128;

/// The longest `RuntimeIdentifier` the model admits (`@length(min: 2, max: 2048)`).
const MAX_RUNTIME_IDENTIFIER: usize = 2048;

/// The error code a broken input constraint is refused under, and the one a parameter the
/// service itself will not accept is refused under.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The clause AWS states for a value outside its member's `@pattern`.
fn pattern_clause(value: &str, member: &str, pattern: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {pattern}"
    )
}

/// The clause AWS states for a value longer than its member's `@length` maximum.
fn length_clause(value: &str, member: &str, max: usize) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have length \
         less than or equal to {max}"
    )
}

/// The envelope AWS states over `clauses`.
fn aggregated(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// Assert `answer` is the refusal `code` with `message`.
fn assert_refused(case: &str, answer: &Answer, status: u16, code: &str, message: &str) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answer.status, answer.body
    );
    let stated = text(&answer.body, "/__type");
    assert!(
        stated.ends_with(code),
        "case {case:?}: expected the error code {code}, got {stated:?}"
    );
    // The two spellings of the prose member across this service's error shapes: a
    // constraint refusal carries `message`, the modelled exceptions carry `Message`.
    let said = match at(&answer.body, "/message") {
        Value::Null => text(&answer.body, "/Message"),
        carried => carried.as_str().unwrap_or_default().to_string(),
    };
    assert_eq!(
        said, message,
        "case {case:?}: expected the message {message:?}, got {said:?}"
    );
}

/// Address `identifier` through each operation this model binds under `/{RuntimeName}`,
/// returning what the emulator answered.
async fn addressed(router: &MultiServiceRouter, identifier: &str) -> Vec<(&'static str, Answer)> {
    let mut answers = Vec::new();
    answers.push((
        "GetRuntime",
        call(router, "GET", &format!("{PREFIX}/{identifier}"), None).await,
    ));
    answers.push((
        "UpdateRuntime",
        call(
            router,
            "PUT",
            &format!("{PREFIX}/{identifier}"),
            Some(json!({ "Description": "nothing to update" })),
        )
        .await,
    ));
    answers.push((
        "DeleteRuntime",
        call(router, "DELETE", &format!("{PREFIX}/{identifier}"), None).await,
    ));
    answers.push((
        "ListRuntimeVersions",
        call(
            router,
            "GET",
            &format!("{PREFIX}/{identifier}/versions"),
            None,
        )
        .await,
    ));
    answers.push((
        "ListRuntimeAliases",
        call(router, "GET", &format!("{PREFIX}/{identifier}/aliases"), None).await,
    ));
    answers
}

/// RULE 1: a member that breaks both its `@pattern` and its `@length` is refused with the two
/// clauses aggregated, PATTERN first; a member that breaks one of them is refused with that
/// one alone.
///
/// The rows span what the rule generalises over: which MEMBER broke (`CreateRuntime.Name`
/// bound at `name`, and the `RuntimeIdentifier` every operation under `/{RuntimeName}` binds
/// at `runtimeName`, with its own pattern and its own, far larger, maximum), HOW the value
/// broke (both constraints, the pattern alone, the length alone), and WHICH characters put it
/// outside the grammar (a trailing hyphen, an uppercase letter, a character the grammar never
/// admits).
#[tokio::test]
async fn a_members_pattern_clause_is_stated_ahead_of_its_length_clause() {
    let router = emulator();

    // Each row: the `Name` a create carried, and the clauses the refusal states, in order.
    let too_long_and_shaped_wrong = format!("{}-", "a".repeat(MAX_RUNTIME_NAME));
    let too_long_and_uppercase = format!("A{}", "a".repeat(MAX_RUNTIME_NAME));
    let too_long_alone = "a".repeat(MAX_RUNTIME_NAME + 1);
    let names = [
        (
            "a name both too long and outside its pattern",
            too_long_and_shaped_wrong.clone(),
            vec![
                pattern_clause(&too_long_and_shaped_wrong, "name", RUNTIME_NAME_PATTERN),
                length_clause(&too_long_and_shaped_wrong, "name", MAX_RUNTIME_NAME),
            ],
        ),
        (
            "a name too long and carrying an uppercase letter",
            too_long_and_uppercase.clone(),
            vec![
                pattern_clause(&too_long_and_uppercase, "name", RUNTIME_NAME_PATTERN),
                length_clause(&too_long_and_uppercase, "name", MAX_RUNTIME_NAME),
            ],
        ),
        (
            "a name that only breaks the pattern",
            "not valid".to_string(),
            vec![pattern_clause("not valid", "name", RUNTIME_NAME_PATTERN)],
        ),
        (
            "a name that only breaks the pattern, on its last character",
            "runtime.".to_string(),
            vec![pattern_clause("runtime.", "name", RUNTIME_NAME_PATTERN)],
        ),
        (
            // The grammar bounds the same 128 characters the `@length` maximum does, so a
            // value past that maximum is outside the pattern as well: the pair is what a
            // too-long name is always refused with, pattern first.
            "a name one character past the maximum",
            too_long_alone.clone(),
            vec![
                pattern_clause(&too_long_alone, "name", RUNTIME_NAME_PATTERN),
                length_clause(&too_long_alone, "name", MAX_RUNTIME_NAME),
            ],
        ),
    ];
    for (case, name, clauses) in &names {
        let refused = call(&router, "POST", PREFIX, Some(json!({ "Name": name }))).await;
        assert_refused(
            case,
            &refused,
            400,
            VALIDATION_EXCEPTION,
            &aggregated(clauses),
        );
    }

    // The same pair on the identifier every operation under `/{RuntimeName}` binds: a
    // different member, a different pattern and a far larger maximum, stated the same way.
    let long_identifier = format!("{}-", "a".repeat(MAX_RUNTIME_IDENTIFIER));
    let expected = aggregated(&[
        pattern_clause(
            &long_identifier,
            "runtimeName",
            RUNTIME_IDENTIFIER_PATTERN,
        ),
        length_clause(&long_identifier, "runtimeName", MAX_RUNTIME_IDENTIFIER),
    ]);
    for (operation, answer) in addressed(&router, &long_identifier).await {
        assert_refused(
            &format!("an identifier both too long and outside its pattern, through {operation}"),
            &answer,
            400,
            VALIDATION_EXCEPTION,
            &expected,
        );
    }

    // And the model's anchors never reach the wire, whichever member was refused.
    let refused = call(
        &router,
        "POST",
        PREFIX,
        Some(json!({ "Name": "not valid" })),
    )
    .await;
    let stated = text(&refused.body, "/message");
    assert!(
        !stated.contains('^') && !stated.contains('$'),
        "a published expression carries none of the model's whole-string anchors, got \
         {stated:?}"
    );
}

/// Create a runtime named `name` carrying `lifecycle` as its `ReleaseLifecycle`.
async fn create_with_lifecycle(
    router: &MultiServiceRouter,
    name: &str,
    lifecycle: Value,
) -> Answer {
    call(
        router,
        "POST",
        PREFIX,
        Some(json!({ "Name": name, "ReleaseLifecycle": lifecycle })),
    )
    .await
}

/// RULE 2: a `RuntimeLifecycleDate` that is not a day of the calendar is refused, naming the
/// member it arrived on and the value the request wrote, and nothing is created.
///
/// The rows span every way a `^\d{4}-\d{2}-\d{2}$` string can fail to be a date — a month
/// past December, a zero month, a day past the month's length (including the two February
/// lengths and a thirty-first of a thirty-day month), a zero day — against the days that ARE
/// dates, including the two leap-year rules a February 29 turns on (divisible by four, and
/// the century that is not a leap year unless divisible by four hundred).
#[tokio::test]
async fn a_lifecycle_date_that_is_no_calendar_day_is_refused() {
    let router = emulator();

    // Each row: the value, and whether the calendar holds it.
    let dates = [
        ("the thirtieth of February", "2030-02-30", false),
        ("the twenty-ninth of a common February", "2031-02-29", false),
        ("the twenty-ninth of a century February", "2100-02-29", false),
        ("the thirty-first of a thirty-day month", "2030-04-31", false),
        ("a month past December", "2030-13-01", false),
        ("a zero month", "2030-00-10", false),
        ("a zero day", "2030-01-00", false),
        ("a day past the longest month", "2030-01-32", false),
        ("the twenty-ninth of a leap February", "2032-02-29", true),
        ("the twenty-ninth of a four-hundred-year February", "2000-02-29", true),
        ("the twenty-eighth of a common February", "2031-02-28", true),
        ("the last day of the year", "2030-12-31", true),
        ("the first day of the year", "2030-01-01", true),
    ];
    // Every member of `RuntimeReleaseLifecycle` that carries a `RuntimeLifecycleDate`
    // (`smithy_query(query="shape",shape="RuntimeReleaseLifecycle")`).
    let members = [
        "DeprecationDate",
        "FunctionCreateBlockDate",
        "FunctionUpdateBlockDate",
    ];

    for (index, (case, date, is_a_date)) in dates.iter().enumerate() {
        for member in members {
            let case = format!("{case} on {member}");
            let name = format!("lifecycle-date-{index}-{}", member.to_lowercase());
            let created =
                create_with_lifecycle(&router, &name, json!({ member: date })).await;
            if *is_a_date {
                assert_eq!(
                    created.status, 202,
                    "case {case:?}: a real calendar date is accepted, got {} with {:?}",
                    created.status, created.body
                );
                continue;
            }
            assert_refused(
                &case,
                &created,
                400,
                INVALID_PARAMETER,
                &format!(
                    "Invalid {member} '{date}'. It must be a real calendar date in yyyy-mm-dd \
                     form."
                ),
            );
            // Refused before anything is written: the runtime the call asked for is not
            // there afterwards.
            let read = call(&router, "GET", &format!("{PREFIX}/{name}"), None).await;
            assert_eq!(
                read.status, 404,
                "case {case:?}: a refused create writes no runtime, got {} with {:?}",
                read.status, read.body
            );
        }
    }
}

/// RULE 2, through every operation that carries a `ReleaseLifecycle`: the same refusal,
/// wherever the lifecycle arrives.
#[tokio::test]
async fn every_operation_carrying_a_lifecycle_refuses_a_date_that_is_no_calendar_day() {
    let router = emulator();
    let held = create_with_lifecycle(&router, "lifecycle-host", json!({})).await;
    assert_eq!(held.status, 202, "setup: the runtime must be created");
    let version = call(
        &router,
        "POST",
        &format!("{PREFIX}/lifecycle-host/versions"),
        Some(json!({ "Name": "v1", "ImageUri": "registry/image:v1" })),
    )
    .await;
    assert_eq!(version.status, 201, "setup: the version must be created");

    let impossible = "2030-02-30";
    let lifecycle = json!({ "DeprecationDate": impossible });
    let rows = [
        (
            "CreateRuntime",
            "POST",
            PREFIX.to_string(),
            json!({ "Name": "lifecycle-create", "ReleaseLifecycle": lifecycle }),
        ),
        (
            "UpdateRuntime",
            "PUT",
            format!("{PREFIX}/lifecycle-host"),
            json!({ "ReleaseLifecycle": lifecycle }),
        ),
        (
            "CreateRuntimeAlias",
            "POST",
            format!("{PREFIX}/lifecycle-host/aliases"),
            json!({
                "Name": "live",
                "RuntimeVersion": "v1",
                "ReleaseLifecycle": lifecycle,
            }),
        ),
        (
            "UpdateRuntimeAlias",
            "PUT",
            format!("{PREFIX}/lifecycle-host/aliases/live"),
            json!({ "RuntimeVersion": "v1", "ReleaseLifecycle": lifecycle }),
        ),
    ];
    for (operation, method, uri, body) in &rows {
        let refused = call(&router, method, uri, Some(body.clone())).await;
        assert_refused(
            operation,
            &refused,
            400,
            INVALID_PARAMETER,
            &format!(
                "Invalid DeprecationDate '{impossible}'. It must be a real calendar date in \
                 yyyy-mm-dd form."
            ),
        );
    }
}

/// The names reported by a listing of `collection`.
fn listed(answer: &Answer) -> Vec<String> {
    at(&answer.body, "/Items")
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE 3: a `NextToken` the service did not issue for this listing is refused, and one it
/// DID issue pages the listing to exhaustion.
///
/// The rows span the three listings this model paginates and the values a caller can present
/// that the service never issued: a plain item name (what a cursor used to be read as), a
/// token of a listing of another collection, a token of the same collection under another
/// parent, and an issued token with a character changed.
#[tokio::test]
async fn a_pagination_token_is_honoured_only_where_the_service_issued_it() {
    let router = emulator();
    for name in ["cherry", "apple", "banana"] {
        let created = call(&router, "POST", PREFIX, Some(json!({ "Name": name }))).await;
        assert_eq!(created.status, 202, "setup: the runtime {name} must be created");
        for child in ["v1", "v2"] {
            let version = call(
                &router,
                "POST",
                &format!("{PREFIX}/{name}/versions"),
                Some(json!({ "Name": child, "ImageUri": format!("registry/{name}:{child}") })),
            )
            .await;
            assert_eq!(version.status, 201, "setup: {name}/{child} must be created");
        }
    }

    // Each row: the listing, and one page of it taken so a token of ITS OWN is in hand.
    let listings = [
        ("ListRuntimes", PREFIX.to_string()),
        (
            "ListRuntimeVersions",
            format!("{PREFIX}/apple/versions"),
        ),
        (
            "ListRuntimeVersions of another runtime",
            format!("{PREFIX}/banana/versions"),
        ),
        (
            "ListRuntimeAliases",
            format!("{PREFIX}/apple/aliases"),
        ),
    ];
    let mut issued: Vec<(&str, String, String)> = Vec::new();
    for (listing, uri) in &listings {
        let page = call(&router, "GET", &format!("{uri}?maxResults=1"), None).await;
        assert_eq!(
            page.status, 200,
            "case {listing:?}: the first page must be served, got {} with {:?}",
            page.status, page.body
        );
        if let Some(token) = at(&page.body, "/NextToken").as_str() {
            issued.push((listing, uri.clone(), token.to_string()));
        }
    }
    assert!(
        issued.len() >= 2,
        "setup: at least two listings must hand out a token of their own, got {:?}",
        issued.iter().map(|(listing, ..)| *listing).collect::<Vec<_>>()
    );

    // A token is honoured by the listing that minted it...
    for (listing, uri, token) in &issued {
        let resumed = call(
            &router,
            "GET",
            &format!("{uri}?maxResults=1&nextToken={token}"),
            None,
        )
        .await;
        assert_eq!(
            resumed.status, 200,
            "case {listing:?}: a token this listing issued is honoured, got {} with {:?}",
            resumed.status, resumed.body
        );
        assert_eq!(
            listed(&resumed).len(),
            1,
            "case {listing:?}: the resumed page carries what the request asked for, got {:?}",
            resumed.body
        );
    }

    // ...and by no other listing, and by none at all for a value the service never issued.
    for (listing, uri, token) in &issued {
        let mut refused: Vec<(String, String)> = vec![
            (
                "a plain item name".to_string(),
                "apple".to_string(),
            ),
            (
                "an issued token with its last character changed".to_string(),
                format!(
                    "{}{}",
                    &token[..token.len() - 1],
                    if token.ends_with('0') { '1' } else { '0' }
                ),
            ),
            (
                "an issued token cut short".to_string(),
                token[..token.len() - 2].to_string(),
            ),
            (
                "a value outside the token's alphabet".to_string(),
                "not-a-token".to_string(),
            ),
        ];
        for (other, _, foreign) in &issued {
            if other != listing {
                refused.push((format!("a token of {other:?}"), foreign.clone()));
            }
        }
        for (case, value) in &refused {
            let answer = call(
                &router,
                "GET",
                &format!("{uri}?maxResults=1&nextToken={value}"),
                None,
            )
            .await;
            assert_refused(
                &format!("{case} presented to {listing:?}"),
                &answer,
                400,
                INVALID_PARAMETER,
                "Invalid pagination token",
            );
        }
    }

    // The positive half of the rule: paging with the tokens the service hands back walks the
    // whole listing once, in its one stable order.
    for page_size in [1_usize, 2] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..8 {
            let query = match &token {
                Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
                None => format!("?maxResults={page_size}"),
            };
            let page = call(&router, "GET", &format!("{PREFIX}{query}"), None).await;
            assert_eq!(
                page.status, 200,
                "case page size {page_size}: ListRuntimes must be served, got {} with {:?}",
                page.status, page.body
            );
            seen.extend(listed(&page));
            token = at(&page.body, "/NextToken").as_str().map(ToString::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen,
            vec![
                "apple".to_string(),
                "banana".to_string(),
                "cherry".to_string()
            ],
            "case page size {page_size}: paging with the service's own tokens reports every \
             runtime once, in order"
        );
    }
}
