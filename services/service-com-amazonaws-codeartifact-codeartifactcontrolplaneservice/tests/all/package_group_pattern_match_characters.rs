// SPDX-License-Identifier: CC0-1.0

//! What a `packageGroup` pattern has to END in, over the wire.
//!
//! A package group's identifier is a path from the domain root whose FINAL character says how
//! the pattern matches the packages under that path: `*` for everything at or below it, `~`
//! for the names carrying the last segment as a prefix, and `$` for the one package the path
//! names exactly. A path ending in anything else states no matching behaviour, so it names no
//! group this service could ever hold — a bad REQUEST at every operation that takes one,
//! rather than a lookup that is bound to miss.
//!
//! `PackageGroupPattern` is modelled with length bounds and a no-control-character expression
//! only (`smithy_query(query="shape",shape="PackageGroupPattern")`: len 2..520, pattern
//! `^[^\p{C}\p{IsWhitespace}]+$`), so the boundary validator admits such a value and the
//! requirement is this service's own to state.
//!
//! The rules under test, each over a TABLE rather than one example:
//!
//! 1. Every operation whose `packageGroup` member targets `PackageGroupPattern` refuses a
//!    pattern that ends in anything else with `400 ValidationException`, in the counted
//!    envelope this service states every member-level requirement in: the character the value
//!    ended with, and the set it had to end with. It is decided on the INPUT, ahead of any
//!    lookup, so the answer does not depend on what the domain holds.
//! 2. Each of the three match characters is accepted: a pattern ending in one is created and
//!    read back, so the refusal above is about the terminator and nothing else.
//! 3. The requirements this service enforces on a pattern are stated in the order they build
//!    on each other — a value that is no path from the root, and a path naming no format, are
//!    refused for THAT instead, because a value that is not a path has no terminator to judge.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_domain, emulator, Answer};
use crate::resource_tags::encode_query;

/// The domain every case below addresses.
const DOMAIN: &str = "group-terminators";

/// The characters a pattern may end in, and what each says about the packages it matches.
/// Taken from the refusal's own requirement text, which lists the set it enforces.
const MATCH_CHARACTERS: [char; 3] = ['*', '~', '$'];

/// The clause a refused `packageGroup` contributes to the counted envelope, as this service
/// states one for any member-level requirement: the value, the member and what it failed.
fn envelope(pattern: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{pattern}' at 'packageGroup' failed to satisfy \
         constraint: {requirement}"
    )
}

/// RULE 1: the requirement a pattern whose final character is not a match character failed.
fn terminator_requirement(last: char) -> String {
    format!(
        "Pattern cannot end with '{last}'. Pattern must end with one of the following match \
         characters: *~$"
    )
}

/// One operation that takes a `packageGroup` pattern: how the wire reaches it, and where the
/// member travels — a query parameter for the reads, a body member for the two writes that
/// carry it there.
#[derive(Debug)]
struct GroupOperation {
    name: &'static str,
    method: &'static str,
    path: &'static str,
    /// The query members this operation carries beyond `domain` and the pattern.
    extra_query: &'static str,
    /// Whether the pattern travels in the body rather than in the `package-group` query
    /// parameter.
    pattern_in_body: bool,
    /// Whether it carries a body at all.
    body: bool,
}

/// Every operation whose `packageGroup` member targets `PackageGroupPattern`
/// (`smithy_query(query="operation")` on each): the two writes that name the group in their
/// body, and the four calls that address it in the query string. `DeletePackageGroup` is NOT
/// among them — its member targets a plain `String` with no constraints at all, so the shape
/// of the identifier is not judged there.
const GROUP_OPERATIONS: [GroupOperation; 6] = [
    GroupOperation {
        name: "CreatePackageGroup",
        method: "POST",
        path: "/v1/package-group",
        extra_query: "",
        pattern_in_body: true,
        body: true,
    },
    GroupOperation {
        name: "UpdatePackageGroup",
        method: "PUT",
        path: "/v1/package-group",
        extra_query: "",
        pattern_in_body: true,
        body: true,
    },
    GroupOperation {
        name: "DescribePackageGroup",
        method: "GET",
        path: "/v1/package-group",
        extra_query: "",
        pattern_in_body: false,
        body: false,
    },
    GroupOperation {
        name: "ListSubPackageGroups",
        method: "POST",
        path: "/v1/package-groups/sub-groups",
        extra_query: "",
        pattern_in_body: false,
        body: true,
    },
    GroupOperation {
        name: "ListAllowedRepositoriesForGroup",
        method: "GET",
        path: "/v1/package-group-allowed-repositories",
        extra_query: "&originRestrictionType=PUBLISH",
        pattern_in_body: false,
        body: false,
    },
    GroupOperation {
        name: "UpdatePackageGroupOriginConfiguration",
        method: "PUT",
        path: "/v1/package-group-origin-configuration",
        extra_query: "",
        pattern_in_body: false,
        body: true,
    },
];

/// Ask `operation` about `pattern` in `domain`.
async fn ask(
    router: &MultiServiceRouter,
    operation: &GroupOperation,
    domain: &str,
    pattern: &str,
) -> Answer {
    let mut uri = format!("{}?domain={domain}", operation.path);
    if !operation.pattern_in_body {
        uri.push_str(&format!("&package-group={}", encode_query(pattern)));
    }
    uri.push_str(operation.extra_query);
    let body: Option<Value> = if operation.pattern_in_body {
        Some(json!({ "packageGroup": pattern }))
    } else if operation.body {
        Some(json!({}))
    } else {
        None
    };
    call(router, operation.method, &uri, body).await
}

/// The patterns RULE 1 is asserted over. The rows differ along what the rule generalises
/// over: the character the pattern ends in (a letter, a digit, the path separator itself, the
/// scope sigil a caller might mistake for a terminator, and a non-ASCII character), how deep
/// the path runs, and which format segment it names.
const REFUSED: [(&str, &str, char); 6] = [
    ("a name with no terminator", "/generic/team/widget", 't'),
    ("a format segment alone", "/npm", 'm'),
    ("a path left open", "/npm/@scope/", '/'),
    ("a digit at the end", "/maven/com.example/lib2", '2'),
    ("the scope sigil at the end", "/npm/@scope", 'e'),
    ("a non-ASCII final character", "/pypi/caffè", 'è'),
];

/// RULE 1: every operation refuses a terminator-less pattern on the input, in one sentence.
#[tokio::test]
async fn a_pattern_that_states_no_match_behaviour_is_refused_by_every_operation() {
    let router = emulator();
    assert_eq!(
        create_domain(&router, DOMAIN, None).await.status,
        200,
        "setup: the domain must be created"
    );
    // One group the domain DOES hold, so a refusal below cannot be the lookup missing.
    let held = call(
        &router,
        "POST",
        &format!("/v1/package-group?domain={DOMAIN}"),
        Some(json!({ "packageGroup": "/npm/*" })),
    )
    .await;
    assert_eq!(held.status, 200, "setup: /npm/* must be created, got {held:?}");

    for operation in &GROUP_OPERATIONS {
        for (label, pattern, last) in REFUSED {
            let case = format!("{}/{label}", operation.name);
            let answer = ask(&router, operation, DOMAIN, pattern).await;
            assert_eq!(
                (answer.status, answer.code(), answer.message()),
                (
                    400,
                    "ValidationException".to_string(),
                    envelope(pattern, &terminator_requirement(last))
                ),
                "case {case:?}: expected the terminator requirement for {pattern:?}, got \
                 {answer:?}"
            );
        }
    }

    // The refusal is about the REQUEST, so a domain the store does not hold at all answers it
    // too: nothing was looked up.
    for operation in &GROUP_OPERATIONS {
        let case = format!("{}/an absent domain", operation.name);
        let answer = ask(&router, operation, "no-such-domain", REFUSED[0].1).await;
        assert_eq!(
            (answer.status, answer.code()),
            (400, "ValidationException".to_string()),
            "case {case:?}: the pattern is judged ahead of the domain, got {answer:?}"
        );
    }
}

/// RULE 2: each match character is accepted — the group is created and reads back.
#[tokio::test]
async fn a_pattern_ending_in_each_match_character_is_served() {
    let router = emulator();
    let domain = "group-terminators-ok";
    assert_eq!(
        create_domain(&router, domain, None).await.status,
        200,
        "setup: the domain must be created"
    );

    for last in MATCH_CHARACTERS {
        // The same path under three different terminators: only the final character differs,
        // so what the rows prove is the terminator and not the path.
        let pattern = format!("/generic/team/widget{last}");
        let created = call(
            &router,
            "POST",
            &format!("/v1/package-group?domain={domain}"),
            Some(json!({ "packageGroup": pattern })),
        )
        .await;
        assert_eq!(
            (created.status, created.code()),
            (200, String::new()),
            "case {pattern:?}: a pattern ending in a match character must be created, got \
             {created:?}"
        );
        assert_eq!(
            created.group()["pattern"].as_str(),
            Some(pattern.as_str()),
            "case {pattern:?}: the answer must carry the pattern the caller sent, got {created:?}"
        );

        // Read back through the operation that addresses it in the query string, so the
        // acceptance is a stored group rather than one create's answer.
        let described = call(
            &router,
            "GET",
            &format!(
                "/v1/package-group?domain={domain}&package-group={}",
                encode_query(&pattern)
            ),
            None,
        )
        .await;
        assert_eq!(
            (described.status, described.code()),
            (200, String::new()),
            "case {pattern:?}: the created group must read back, got {described:?}"
        );
        assert_eq!(
            described.group()["pattern"].as_str(),
            Some(pattern.as_str()),
            "case {pattern:?}: the read must describe the same group, got {described:?}"
        );
    }
}

/// RULE 3: the requirements are stated in the order they build on each other, so a value that
/// is no path at all is refused for that rather than for its final character.
#[tokio::test]
async fn the_first_requirement_a_pattern_breaks_is_the_one_stated() {
    let router = emulator();
    assert_eq!(
        create_domain(&router, DOMAIN, None).await.status,
        200,
        "setup: the domain must be created"
    );

    // (case, pattern, the requirement stated). Each row breaks the terminator rule TOO, which
    // is what makes the order observable.
    let rows: [(&str, &str, &str); 4] = [
        (
            "no leading separator",
            "npm/scope",
            "Pattern must start with '/'.",
        ),
        (
            "a bare name",
            "widget",
            "Pattern must start with '/'.",
        ),
        (
            "the root separator alone",
            "//",
            "Pattern must specify a package format or * to match all package formats.",
        ),
        (
            "a deeper path under no format",
            "//npm/scope",
            "Pattern must specify a package format or * to match all package formats.",
        ),
    ];

    for (case, pattern, requirement) in rows {
        let answer = call(
            &router,
            "GET",
            &format!(
                "/v1/package-group?domain={DOMAIN}&package-group={}",
                encode_query(pattern)
            ),
            None,
        )
        .await;
        assert_eq!(
            (answer.status, answer.code(), answer.message()),
            (
                400,
                "ValidationException".to_string(),
                envelope(pattern, requirement)
            ),
            "case {case:?}: expected the requirement a value of this shape breaks first, got \
             {answer:?}"
        );
    }
}
