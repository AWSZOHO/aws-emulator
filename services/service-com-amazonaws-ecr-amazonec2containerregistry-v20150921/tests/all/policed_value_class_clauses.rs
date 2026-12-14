// SPDX-License-Identifier: CC0-1.0

//! WHOSE rule a refused value broke, as the clause words it, over the wire.
//!
//! The rule under test: a constraint ECR's OWN validator judges a submitted value against —
//! a value class the registry has to READ before a call can do its work — is stated in ECR's
//! own wording, the requirement alone with no `Member` in front of it, whatever constraint
//! class the value broke; every other class keeps the `Member must …` wording the
//! model-driven boundary walk states a modelled constraint in, and so does an ABSENT member,
//! which no value-level validator ever sees. The grammar of a class the model constrains not
//! at all — the content digest an image is addressed by — is ECR's own too, so it is stated
//! the same way, over the expression ECR publishes for the class and with nothing of the
//! request in it.
//!
//! The wire harness is `crate::wire`'s: every case goes through the router, so it exercises
//! routing, deserialization, the handler, the persisted state and serialization — the same
//! path a client takes.

use serde_json::{json, Value};

use crate::wire::{call, emulator, ok};

/// The whole clause, written out literally — the service builds exactly this from the
/// request and the model, so computing it from the implementation would assert nothing.
fn clause(parameter: &str, constraint: &str) -> String {
    format!("Invalid parameter at '{parameter}' failed to satisfy constraint: '{constraint}'")
}

/// `RepositoryName`'s expression as ECR PUBLISHES it: the class
/// `smithy_query(query="shape", shape="RepositoryName")` spells
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$`, stated
/// without the anchors and with no backslash before a slash.
const REPOSITORY_NAME_EXPRESSION: &str =
    r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*";

/// `Prefix`'s expression as the model spells it
/// (`smithy_query(query="shape", shape="Prefix")`), which is a class ECR does NOT police in
/// its own code: the walk states it, escapes and anchors included.
const PREFIX_PATTERN: &str =
    r"^([a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*\/?|ROOT)$";

/// `LifecyclePolicyText`'s modelled minimum length
/// (`smithy_query(query="shape", shape="LifecyclePolicyText")`: `@length(min: 100, max:
/// 30720)`), the bound the walk-worded length row below misses.
const POLICY_TEXT_MINIMUM: usize = 100;

/// The error every row of these suites is refused with: 57 of this model's 58 operations
/// declare it, and it is what ECR states a refused parameter as.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// Call `operation` with `request` and answer the clause it was refused with.
async fn refused_clause(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> String {
    let answer = call(router, operation, request).await;
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 from {operation}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        INVALID_PARAMETER,
        "case {case:?}: expected {INVALID_PARAMETER} from {operation}, got {:?}",
        answer.body
    );
    answer.message().to_string()
}

/// A requirement about a value of a class ECR polices itself is stated in ECR's own wording;
/// every other class keeps the walk's.
///
/// The rows differ along what the rule generalises over: which constraint the value broke
/// (`@pattern`, both ends of a `@length`, a `@range`, `@required`), whether the value sits
/// at the top level of the request or is one element of a list (and which element, so no
/// position reaches the clause), which operation carries it, and — the other half of the
/// rule — which value CLASS the member targets, with the same constraint class stated in
/// each of the two wordings.
#[tokio::test]
async fn whose_rule_a_value_broke_decides_how_the_requirement_reads() {
    let too_long_name = "a".repeat(257);
    // One character below the policy text's modelled minimum, as a JSON object so nothing
    // but that bound can be what refuses it.
    let short_policy = format!("{{{}}}", " ".repeat(POLICY_TEXT_MINIMUM - 3));
    assert_eq!(
        short_policy.len(),
        POLICY_TEXT_MINIMUM - 1,
        "the walk-worded length row must send one character below the minimum, sent {}",
        short_policy.len()
    );
    // (case, operation, request, the parameter the clause names, the constraint it states)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            // The recorded instance: one value of a batch read's name list, below the
            // class's modelled minimum.
            "a name under the minimum, as one value of a batched lookup's list",
            "BatchGetRepositoryScanningConfiguration",
            json!({"repositoryNames": ["a"]}),
            "repositoryName",
            "must have length greater than or equal to 2".to_string(),
        ),
        (
            "the same list's value over the class's maximum",
            "BatchGetRepositoryScanningConfiguration",
            json!({"repositoryNames": [too_long_name.clone()]}),
            "repositoryName",
            "must have length less than or equal to 256".to_string(),
        ),
        (
            "the SECOND value of a name list, so no position reaches the clause",
            "DescribeRepositories",
            json!({"repositoryNames": ["well-formed", "a"]}),
            "repositoryName",
            "must have length greater than or equal to 2".to_string(),
        ),
        (
            "the same class as a top-level member, on the operation that deletes a policy",
            "DeleteLifecyclePolicy",
            json!({"repositoryName": "a"}),
            "repositoryName",
            "must have length greater than or equal to 2".to_string(),
        ),
        (
            "the same class as a top-level member, on the operation that reads one",
            "GetLifecyclePolicy",
            json!({"repositoryName": too_long_name.clone()}),
            "repositoryName",
            "must have length less than or equal to 256".to_string(),
        ),
        (
            // The same class on the one operation whose name the BOUNDARY does not judge
            // at all (`ListImages` takes the expression off its name so a name the
            // registry holds no repository for reaches the lookup): the bound is judged
            // where the name reaches that lookup, and reads the same, because the wording
            // follows from the class and not from which validator caught the value.
            "the policed class on the operation whose name reaches the lookup",
            "ListImages",
            json!({"repositoryName": "a"}),
            "repositoryName",
            "must have length greater than or equal to 2".to_string(),
        ),
        (
            "that operation's name over the class's maximum",
            "ListImages",
            json!({"repositoryName": too_long_name.clone()}),
            "repositoryName",
            "must have length less than or equal to 256".to_string(),
        ),
        (
            // The same class, another constraint: the expression is stated in that same
            // wording, which is what makes the voice the CLASS's rather than the
            // constraint's.
            "the same class outside its expression",
            "CreateRepository",
            json!({"repositoryName": "Invalid_Name"}),
            "repositoryName",
            format!("must satisfy regular expression '{REPOSITORY_NAME_EXPRESSION}'"),
        ),
        (
            // The other class ECR polices itself: the account id it resolves a registry by,
            // whose expression ECR states bare.
            "the account-id class outside its expression",
            "CreateRepository",
            json!({"repositoryName": "well-formed", "registryId": "00000000000"}),
            "registryId",
            "must satisfy regular expression [0-9]{12}".to_string(),
        ),
        (
            // The other half of the rule, same constraint class as the rows above: a
            // `@length` minimum of a class ECR does NOT police in its own code keeps the
            // walk's wording.
            "another class under its own length minimum",
            "PutLifecyclePolicy",
            json!({"repositoryName": "well-formed", "lifecyclePolicyText": short_policy}),
            "lifecyclePolicyText",
            format!("Member must have length greater than or equal to {POLICY_TEXT_MINIMUM}"),
        ),
        (
            "another class outside its own expression",
            "CreateRepositoryCreationTemplate",
            json!({"prefix": "Not A Prefix", "appliedFor": ["REPLICATION"]}),
            "prefix",
            format!("Member must satisfy regular expression pattern: {PREFIX_PATTERN}"),
        ),
        (
            "another class under its own range minimum",
            "DescribeRepositories",
            json!({"maxResults": 0}),
            "maxResults",
            "Member must have value greater than or equal to 1".to_string(),
        ),
        (
            // An absent member is the one violation no value-level validator sees — there
            // is no value ECR's own code could have read — so it keeps the walk's wording
            // even for a class ECR polices.
            "the policed class left out of the request altogether",
            "ListImages",
            json!({}),
            "repositoryName",
            "Member must not be null".to_string(),
        ),
    ];

    let router = emulator();
    for (case, operation, request, parameter, constraint) in rows {
        let expected = clause(parameter, &constraint);
        let message = refused_clause(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause {expected:?}, got {message:?}"
        );
    }
}

/// The expression ECR PUBLISHES for the content digest an image is addressed by: the model
/// gives `ImageDigest` neither a `@length` nor a `@pattern`
/// (`smithy_query(query="shape", shape="ImageDigest")`), so the grammar a refusal states is
/// the one ECR's own validator holds for the class.
const IMAGE_DIGEST_EXPRESSION: &str = "[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}";

/// A digest that is not a content digest is refused on the member that CARRIES it, with the
/// grammar ECR publishes and nothing of the request in the sentence.
///
/// The rows differ along what the rule generalises over: how the digest is malformed (no
/// separator, an empty hex half — the recorded shape, an empty algorithm half, a non-hex
/// half, a separator alone), and how the request carries the identifier: as the single
/// `imageId` of three operations that take one, and as one entry of the `imageIds` LIST a
/// read takes — the clause names the digest member either way, never the list.
#[tokio::test]
async fn a_malformed_image_digest_is_refused_with_the_grammar_ecr_publishes() {
    let router = emulator();
    let repository = "digest-grammar";
    ok(
        &router,
        "arranging the digest suite",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    let expected = clause(
        "imageDigest",
        &format!("must satisfy regular expression '{IMAGE_DIGEST_EXPRESSION}'"),
    );
    let malformed = [
        ("no separator at all", "not-a-digest"),
        // The recorded shape: an algorithm prefix with an empty hex half.
        ("an empty hex half", "sha256:"),
        ("an empty algorithm half", ":c3c3c3c3"),
        ("a hex half that is not hexadecimal", "sha256:zzzz"),
        ("a space inside the hex half", "sha256:c3 c3"),
    ];

    for (shape, digest) in malformed {
        // Every operation that takes ONE identifier, plus the read that takes a list of
        // them: the clause belongs to the digest member, not to the member carrying it.
        let requests: Vec<(&str, Value)> = vec![
            (
                "UpdateImageStorageClass",
                json!({
                    "repositoryName": repository,
                    "imageId": {"imageDigest": digest},
                    "targetStorageClass": "ARCHIVE",
                }),
            ),
            (
                "DescribeImageScanFindings",
                json!({"repositoryName": repository, "imageId": {"imageDigest": digest}}),
            ),
            (
                "DescribeImageReplicationStatus",
                json!({"repositoryName": repository, "imageId": {"imageDigest": digest}}),
            ),
            (
                "DescribeImages",
                json!({"repositoryName": repository, "imageIds": [{"imageDigest": digest}]}),
            ),
        ];
        for (operation, request) in requests {
            let case = format!("{shape} on {operation}");
            let message = refused_clause(&router, &case, operation, &request).await;
            assert_eq!(
                message, expected,
                "case {case:?}: expected the clause {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(digest),
                "case {case:?}: the submitted digest must not reach the sentence, got \
                 {message:?}"
            );
        }
    }
}
