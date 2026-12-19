// SPDX-License-Identifier: CC0-1.0

//! How this registry COMPOSES the clauses of a refused request, over the wire.
//!
//! Three rules, each about one half of a clause and none of them about one operation:
//!
//! 1. WHICH member a clause names, and in whose voice, follows from where the request
//!    carries the value. A value the request carries as a parameter of its own — a top-level
//!    member, one value of a list of them, or a member of the single image IDENTIFIER, which
//!    is how a request addresses one image — is named by that parameter, and one of a class
//!    ECR reads in its own code is stated in ECR's own wording. A member of a structure the
//!    request only RECORDS, or of an ENTRY of a list of structures, is named by the path the
//!    walk descended and stated in the `Member must …` wording, the same value class
//!    included.
//! 2. A value of a list whose element class ECR reads no value of is refused at the LIST
//!    member as the request declares it, with the element shape's WHOLE declared constraint
//!    set nested — the set is the model's, so every element failure of one list states the
//!    same one, whichever constraint the value broke.
//! 3. A `@pattern` clause quotes the expression ECR PUBLISHES for the value class, which for
//!    some classes is the model's body without its anchoring; and where one value breaks
//!    several of its class's constraints, the expression clause is stated before the bounds.
//!
//! The wire harness is `crate::wire`'s: every case goes through the router, so each row
//! exercises routing, deserialization and the refusal seam — the path a client takes.

use serde_json::{json, Value};

use crate::wire::{call, emulator, REGISTRY_ID};

/// The error every row of these suites is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole clause, written out literally — the service builds exactly this from the
/// request and the model, so computing it from the implementation would assert nothing.
fn clause(parameter: &str, constraint: &str) -> String {
    format!("Invalid parameter at '{parameter}' failed to satisfy constraint: '{constraint}'")
}

/// The constraint a clause states at a LIST member for its elements: the whole set, bracketed.
fn element_set(requirements: &[&str]) -> String {
    format!("Member must satisfy constraint: [{}]", requirements.join(", "))
}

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

/// `Prefix`'s and `PullThroughCacheRuleRepositoryPrefix`'s `@pattern`, which the model spells
/// identically for both (`smithy_query(query="shape", shape="Prefix")`,
/// `shape="PullThroughCacheRuleRepositoryPrefix"`). ECR publishes this class exactly as the
/// model writes it, anchoring and escaped separator included.
const PREFIX_PATTERN: &str =
    r"^([a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*\/?|ROOT)$";

/// A value of a list whose element class the registry reads no value of is refused at the
/// LIST member, with the element shape's whole declared constraint set nested; a list whose
/// values the registry DOES read is refused one value at a time, with nothing nested.
///
/// The rows differ along what the rule generalises over: which constraint of the element the
/// value broke (both ends of its `@length`, its `@pattern`), how many elements the list
/// carries and WHICH of them offends, which list and which operation carries it (two lists of
/// namespace prefixes with different bounds, and the deprecated account-id list, whose
/// element shape declares one constraint and so nests one clause), and the other half of the
/// rule — a list of names the registry resolves, refused under the singular.
#[tokio::test]
async fn a_list_member_states_the_element_shapes_whole_constraint_set() {
    // `PullThroughCacheRuleRepositoryPrefix` is `@length(min: 2, max: 30)` with the prefix
    // `@pattern`; `Prefix` is `@length(min: 1, max: 256)` with the same expression; `RegistryId`
    // carries a `@pattern` and no `@length` at all.
    let cache_prefix_set = element_set(&[
        "Member must have length less than or equal to 30",
        "Member must have length greater than or equal to 2",
        &format!("Member must satisfy regular expression pattern: {PREFIX_PATTERN}"),
    ]);
    let template_prefix_set = element_set(&[
        "Member must have length less than or equal to 256",
        "Member must have length greater than or equal to 1",
        &format!("Member must satisfy regular expression pattern: {PREFIX_PATTERN}"),
    ]);
    let registry_id_set = element_set(&["Member must satisfy regular expression pattern: [0-9]{12}"]);
    let over_thirty = "a".repeat(31);

    // (case, operation, request, the parameter the clause names, the constraint it states)
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a cache prefix over the element's maximum length",
            "DescribePullThroughCacheRules",
            json!({"ecrRepositoryPrefixes": [over_thirty]}),
            "ecrRepositoryPrefixes",
            &cache_prefix_set,
        ),
        (
            "a cache prefix under the element's minimum length",
            "DescribePullThroughCacheRules",
            json!({"ecrRepositoryPrefixes": ["a"]}),
            "ecrRepositoryPrefixes",
            &cache_prefix_set,
        ),
        (
            "a cache prefix outside the element's expression",
            "DescribePullThroughCacheRules",
            json!({"ecrRepositoryPrefixes": ["Not A Prefix"]}),
            "ecrRepositoryPrefixes",
            &cache_prefix_set,
        ),
        (
            "the SECOND cache prefix, so no position reaches the clause",
            "DescribePullThroughCacheRules",
            json!({"ecrRepositoryPrefixes": ["well-formed", "Not A Prefix"]}),
            "ecrRepositoryPrefixes",
            &cache_prefix_set,
        ),
        (
            "a template prefix outside the element's expression",
            "DescribeRepositoryCreationTemplates",
            json!({"prefixes": ["Not A Prefix"]}),
            "prefixes",
            &template_prefix_set,
        ),
        (
            "a template prefix over the element's maximum length",
            "DescribeRepositoryCreationTemplates",
            json!({"prefixes": ["a".repeat(257)]}),
            "prefixes",
            &template_prefix_set,
        ),
        (
            // A list whose element shape declares ONE constraint nests one clause, which is
            // what shows the set is read off the MODEL rather than written out per list.
            "an account id outside the deprecated list's element expression",
            "GetAuthorizationToken",
            json!({"registryIds": ["00000000000"]}),
            "registryIds",
            &registry_id_set,
        ),
    ];

    let router = emulator();
    for (case, operation, request, parameter, constraint) in rows {
        let expected = clause(parameter, constraint);
        let message = refused_clause(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause {expected:?}, got {message:?}"
        );
    }

    // The other half of the rule: one value of a list whose values the registry RESOLVES is
    // refused under the singular of the list's name, with nothing nested.
    let message = refused_clause(
        &router,
        "one value of a list of names the registry resolves",
        "DescribeRepositories",
        &json!({"repositoryNames": ["well-formed", "a"]}),
    )
    .await;
    assert_eq!(
        message,
        clause(
            "repositoryName",
            "must have length greater than or equal to 2"
        ),
        "a value the registry resolves must be refused one value at a time, got {message:?}"
    );
}

/// The grammar ECR publishes for the TAG an image is addressed by: `ImageTag` is
/// `@length(min: 1, max: 300)` and carries no `@pattern`
/// (`smithy_query(query="shape", shape="ImageTag")`), so a refusal about a tag states the
/// expression ECR's own validator holds for the class, with that bound inline.
const IMAGE_TAG_EXPRESSION: &str = "^[a-zA-Z0-9-_.]{1,300}$";

/// A value of a class ECR reads in its own code is named by the member CARRYING it and stated
/// in ECR's own wording wherever the request carries ONE of it; the same class inside a
/// structure the request only RECORDS, and inside an ENTRY of a list of structures, keeps the
/// walk's path and wording.
///
/// The rows differ along what the rule generalises over: which class the member targets (the
/// image tag, whose whole grammar ECR publishes, and the account id, whose expression it
/// publishes), where the request carries it (a top-level member, the single image identifier,
/// one entry of a list of identifiers — and the second entry, whose position the clause names
/// — and a structure the request records), and which operation carries it.
#[tokio::test]
async fn where_a_request_carries_a_value_decides_the_member_and_the_voice() {
    let over_three_hundred = "t".repeat(301);
    let tag_clause = clause(
        "imageTag",
        &format!("must satisfy regular expression '{IMAGE_TAG_EXPRESSION}'"),
    );
    // A tag inside an ENTRY of a list of identifiers: the entry has a position, so the clause
    // names the path the walk descended — which is what tells a caller which entry of the
    // batch to fix — and states the constraint in the walk's own wording.
    let entry_tag_clause = |position: usize| {
        clause(
            &format!("imageIds.{position}.member.imageTag"),
            "Member must have length less than or equal to 300",
        )
    };
    let identifier = json!({"imageTag": over_three_hundred.clone()});

    // (case, operation, request, the clause expected)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an over-long tag as a top-level member",
            "PutImage",
            json!({
                "repositoryName": "well-formed",
                "imageManifest": "{}",
                "imageTag": over_three_hundred.clone(),
            }),
            tag_clause.clone(),
        ),
        (
            "the same tag inside the single image identifier",
            "DescribeImageReplicationStatus",
            json!({"repositoryName": "well-formed", "imageId": identifier.clone()}),
            tag_clause.clone(),
        ),
        (
            "the same tag inside one entry of a list of identifiers",
            "DescribeImages",
            json!({"repositoryName": "well-formed", "imageIds": [identifier.clone()]}),
            entry_tag_clause(1),
        ),
        (
            "the SECOND entry of that list, whose position the clause names",
            "BatchGetImage",
            json!({
                "repositoryName": "well-formed",
                "imageIds": [{"imageTag": "release"}, identifier.clone()],
            }),
            entry_tag_clause(2),
        ),
        (
            // A third operation taking a list of identifiers: the rule is the carrier's, not
            // the operation's.
            "the same tag in one entry of another operation's list",
            "BatchDeleteImage",
            json!({"repositoryName": "well-formed", "imageIds": [identifier.clone()]}),
            entry_tag_clause(1),
        ),
        (
            // The account-id class as a parameter the request carries: ECR resolves the
            // registry by it, so the clause is in ECR's own voice.
            "the account id the call addresses its registry by",
            "DescribeRepositories",
            json!({"registryId": "00000000000"}),
            clause("registryId", "must satisfy regular expression [0-9]{12}"),
        ),
        (
            // The SAME class inside a structure the request records: nothing resolves it, so
            // the clause names the path the walk descended and states the walk's wording.
            "the same class inside a replication destination",
            "StartReplicationBackfill",
            json!({"destination": {"region": "us-west-2", "registryId": "00000000000"}}),
            clause(
                "destination.registryId",
                "Member must satisfy regular expression pattern: [0-9]{12}",
            ),
        ),
    ];

    let router = emulator();
    for (case, operation, request, expected) in rows {
        let message = refused_clause(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&over_three_hundred),
            "case {case:?}: the submitted value must not reach the sentence, got {message:?}"
        );
    }
}

/// `ReplicationBackfillId`'s expression as ECR publishes it: the class
/// `smithy_query(query="shape", shape="ReplicationBackfillId")` spells
/// `^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`, stated
/// without that anchoring.
const BACKFILL_ID_EXPRESSION: &str =
    "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}";

/// `Region`'s expression as ECR publishes it: `smithy_query(query="shape", shape="Region")`
/// gives `^[0-9a-z-]{2,25}$`, stated without the anchoring.
const REGION_EXPRESSION: &str = "[0-9a-z-]{2,25}";

/// A `@pattern` clause quotes the expression ECR publishes for the value class, which for
/// these classes is the model's body with the anchoring dropped — while a class ECR publishes
/// as the model writes it keeps it.
///
/// The rows differ along what the rule generalises over: which class the member targets (a
/// backfill identifier, a destination Region, a namespace prefix published WITH its
/// anchoring), how the value misses the expression, and which operation carries the member —
/// the expression belongs to the class, so two operations carrying one state the same.
#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_ecr_publishes_for_the_class() {
    let backfill_clause = clause(
        "replicationBackfillId",
        &format!("Member must satisfy regular expression pattern: {BACKFILL_ID_EXPRESSION}"),
    );
    // (case, operation, request, the clause expected)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an identifier of no hexadecimal groups at all",
            "DescribeReplicationBackfillResults",
            json!({"replicationBackfillId": "not-a-uuid"}),
            backfill_clause.clone(),
        ),
        (
            "an identifier whose last group is too short",
            "DescribeReplicationBackfillResults",
            json!({"replicationBackfillId": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeee"}),
            backfill_clause.clone(),
        ),
        (
            "the same class on the operation that stops a backfill",
            "StopReplicationBackfill",
            json!({"replicationBackfillId": "not-a-uuid"}),
            backfill_clause.clone(),
        ),
        (
            "a destination Region carrying a character the class excludes",
            "StartReplicationBackfill",
            json!({"destination": {"region": "US-WEST-2", "registryId": REGISTRY_ID}}),
            clause(
                "destination.region",
                &format!("Member must satisfy regular expression pattern: {REGION_EXPRESSION}"),
            ),
        ),
        (
            // The other half: a class ECR publishes exactly as the model writes it keeps the
            // anchoring and the escaped separator both.
            "a namespace prefix, a class published as the model writes it",
            "CreateRepositoryCreationTemplate",
            json!({"prefix": "Not A Prefix", "appliedFor": ["REPLICATION"]}),
            clause(
                "prefix",
                &format!("Member must satisfy regular expression pattern: {PREFIX_PATTERN}"),
            ),
        ),
    ];

    let router = emulator();
    for (case, operation, request, expected) in rows {
        let message = refused_clause(&router, case, operation, &request).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause {expected:?}, got {message:?}"
        );
    }
}

/// Where one value breaks several of its class's constraints, the EXPRESSION clause is stated
/// before the bounds, and the clauses of one member stand together.
///
/// The rows differ along what the rule generalises over: how many of the class's constraints
/// the value breaks at once (its expression alone, its expression and its length minimum) and
/// which value is submitted.
#[tokio::test]
async fn the_clauses_of_one_member_are_stated_expression_first() {
    let pattern_clause = clause(
        "destination.region",
        &format!("Member must satisfy regular expression pattern: {REGION_EXPRESSION}"),
    );
    let length_clause = clause(
        "destination.region",
        "Member must have length greater than or equal to 2",
    );

    // (case, the region submitted, the clauses expected in order)
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "a region of one character, outside the expression and under the minimum",
            "A",
            vec![pattern_clause.clone(), length_clause.clone()],
        ),
        (
            "another such region, so the order is not one value's",
            "_",
            vec![pattern_clause.clone(), length_clause.clone()],
        ),
        (
            "a region inside the length but outside the expression",
            "US-WEST-2",
            vec![pattern_clause.clone()],
        ),
    ];

    let router = emulator();
    for (case, region, clauses) in rows {
        let expected = clauses.join("; ");
        let message = refused_clause(
            &router,
            case,
            "StartReplicationBackfill",
            &json!({"destination": {"region": region, "registryId": REGISTRY_ID}}),
        )
        .await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clauses {expected:?}, got {message:?}"
        );
    }
}
