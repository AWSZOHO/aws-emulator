// SPDX-License-Identifier: CC0-1.0

//! The VALUE a stack-deployed secret holds when its declaration composes that value with an
//! intrinsic function, end to end over both services' own wires.
//!
//! RULE: **an intrinsic function resolves to its WHOLE value** — the evaluator's ceiling on
//! one evaluated value is a guard on the work a deployment may do, not a limit on what a
//! template may state, so a composed property is handed to the owning service as it resolved
//! and THAT service's own member length is what judges it. For a secret's value that length
//! is 65,536 bytes (`CreateSecret$SecretString`, `@length(min: 1, max: 65536)`): a joined
//! value up to it deploys to `CREATE_COMPLETE` and `GetSecretValue(VersionStage=AWSCURRENT)`
//! serves it byte for byte with `AWSCURRENT` among its `VersionStages`, and a joined value
//! past it is refused by that service, failing the resource with its validation sentence and
//! rolling the stack back.
//!
//! A reader that dropped the property instead would report the stack `CREATE_COMPLETE` with a
//! secret that holds no current version at all: `Ref` publishes an ARN, `ListSecrets` finds
//! the secret under its name, and the first `GetSecretValue` every consumer of it makes is
//! refused as a value that does not exist — and the over-length negative case could never be
//! observed either, because nothing of the value ever reaches the service that bounds it.
//!
//! The rows differ along what the rule generalises over: the SIZE the expression resolves to
//! (well inside the ceiling, one character past the 8,192 bytes the evaluator used to stop
//! at, and exactly the 65,536 bytes the owning member admits), how that size is composed
//! (literal parts, and references to a parameter carrying the documented 4,096-byte maximum)
//! and whether the bytes are one per character (a row of three-byte characters is past the
//! old ceiling in BYTES while its character count is not).
//!
//! Every expected value is composed in the test from the same parts the template declares;
//! nothing is read back out of the answer being checked.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    create_stack, member, output_value, resource_event_reason, router, xml_text,
};
use crate::stack_owned_secret_teardown::{error_code, poll_to_terminal, secretsmanager};

/// The stack the deployed rows live in: one deployment is what the rule is about, so the rows
/// are resources of ONE stack rather than a stack each.
const STACK: &str = "joined-secret-value";

/// The stack the over-length case deploys, which ends rolled back and so cannot share a stack
/// with the rows that must complete.
const REFUSED_STACK: &str = "joined-secret-value-refused";

/// The staging label a secret's current value carries, which is the one a reader asks for.
const AWSCURRENT: &str = "AWSCURRENT";

/// The documented maximum size of one template parameter's value, 4,096 bytes ("Parameters —
/// maximum size of a parameter value: 4,096 bytes", the published CloudFormation quotas) —
/// the largest single value a request can hand an expression to compose with.
const PARAMETER_VALUE_BYTES: usize = 4_096;

/// The maximum length `CreateSecret` admits for a secret's value:
/// `SecretStringType`'s own `@length(min: 1, max: 65536)`
/// (`smithy_query(query="shape",shape="SecretStringType")` on the Secrets Manager model).
const SECRET_STRING_MAX_BYTES: usize = 65_536;

/// The bytes the evaluator used to stop at, which is the boundary the recorded cases sit just
/// past: a row at one character more than this is the shape the finder deployed.
const FORMER_CEILING_BYTES: usize = 8 * 1024;

/// The handler error code CloudFormation reports a resource whose create the owning service
/// refused as outside a member's constraints under.
const INVALID_REQUEST: &str = "HandlerErrorCode: InvalidRequest";

/// The parameter whose value every long row is composed from, carrying the documented
/// 4,096-byte maximum.
const CHUNK_PARAMETER: &str = "Chunk";

/// The sentence Secrets Manager refuses a value past [`SECRET_STRING_MAX_BYTES`] with: the
/// member's own constraint clause, with the VALUE withheld because the member is
/// `@sensitive`.
fn too_long_sentence() -> String {
    format!(
        "1 validation error detected: Value at 'secretString' failed to satisfy constraint: \
         Member must have length less than or equal to {SECRET_STRING_MAX_BYTES}"
    )
}

/// The value the `Chunk` parameter carries: [`PARAMETER_VALUE_BYTES`] single-byte characters,
/// so sixteen of them join to exactly [`SECRET_STRING_MAX_BYTES`].
fn chunk() -> String {
    "c".repeat(PARAMETER_VALUE_BYTES)
}

/// One part of a join: either a literal the template spells out, or a reference to the
/// parameter every long row is composed from.
#[derive(Debug, Clone)]
enum Part {
    Literal(String),
    Chunk,
}

impl Part {
    /// The part as the template declares it.
    fn declared(&self) -> Value {
        match self {
            Part::Literal(text) => json!(text),
            Part::Chunk => json!({ "Ref": CHUNK_PARAMETER }),
        }
    }

    /// The text the part resolves to.
    fn resolved(&self, chunk: &str) -> String {
        match self {
            Part::Literal(text) => text.clone(),
            Part::Chunk => chunk.to_string(),
        }
    }
}

/// `count` copies of one literal part.
fn literals(count: usize, text: &str) -> Vec<Part> {
    (0..count).map(|_| Part::Literal(text.to_string())).collect()
}

/// `count` references to the parameter.
fn chunks(count: usize) -> Vec<Part> {
    (0..count).map(|_| Part::Chunk).collect()
}

/// One declared secret of the stack: a value composed by `Fn::Join` out of `parts`.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    /// The logical id the template declares it under, which also names its output.
    logical_id: &'static str,
    /// The `Name` the declaration states, which is the handle the secret is also read by.
    secret_name: &'static str,
    /// The delimiter the join states, which counts towards the resolved size.
    delimiter: &'static str,
    parts: Vec<Part>,
    /// The size the join must resolve to, asserted on the composed expectation so a row that
    /// no longer spans what it was written for fails loudly rather than silently narrowing.
    expected_bytes: usize,
}

/// The rows whose secrets must deploy and read back whole.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The control: a join well inside the ceiling, which deployed before this rule
            // held as much as after it.
            case: "a join well inside the ceiling",
            logical_id: "Short",
            secret_name: "joined-secret-value-short",
            delimiter: "-",
            parts: literals(4, &"s".repeat(16)),
            expected_bytes: 4 * 16 + 3,
        },
        Row {
            // The recorded shape: twelve parts joining to one character past the bytes the
            // evaluator used to stop at.
            case: "a join one character past the former ceiling",
            logical_id: "OnePast",
            secret_name: "joined-secret-value-one-past",
            delimiter: "",
            parts: {
                let mut parts = literals(11, &"p".repeat(700));
                parts.push(Part::Literal(
                    "q".repeat(FORMER_CEILING_BYTES + 1 - 11 * 700),
                ));
                parts
            },
            expected_bytes: FORMER_CEILING_BYTES + 1,
        },
        Row {
            // Three-byte characters: the size is counted in BYTES, so this row is past the
            // former ceiling while its CHARACTER count is well inside it.
            case: "a join of three-byte characters past the former ceiling in bytes",
            logical_id: "MultiByte",
            secret_name: "joined-secret-value-multi-byte",
            delimiter: "",
            parts: literals(5, &"\u{20ac}".repeat(600)),
            expected_bytes: 5 * 600 * 3,
        },
        Row {
            // The other recorded shape: sixteen references to a parameter carrying the
            // documented maximum, joining to exactly the bytes the owning member admits.
            case: "a join of parameter references to exactly the member's maximum",
            logical_id: "AtTheMaximum",
            secret_name: "joined-secret-value-at-the-maximum",
            delimiter: "",
            parts: chunks(SECRET_STRING_MAX_BYTES / PARAMETER_VALUE_BYTES),
            expected_bytes: SECRET_STRING_MAX_BYTES,
        },
    ]
}

/// The over-length case: the same composition as the row at the maximum plus one character,
/// so the only thing that differs is being past the member's bound.
fn refused_row() -> Row {
    let mut parts = chunks(SECRET_STRING_MAX_BYTES / PARAMETER_VALUE_BYTES);
    parts.push(Part::Literal("x".to_string()));
    Row {
        case: "a join one byte past the member's maximum",
        logical_id: "PastTheMaximum",
        secret_name: "joined-secret-value-past-the-maximum",
        delimiter: "",
        parts,
        expected_bytes: SECRET_STRING_MAX_BYTES + 1,
    }
}

impl Row {
    /// The declaration the template carries for the row.
    fn declaration(&self) -> Value {
        let parts: Vec<Value> = self.parts.iter().map(Part::declared).collect();
        json!({
            "Type": "AWS::SecretsManager::Secret",
            "Properties": {
                "Name": self.secret_name,
                "Description": "a value this stack's template composed",
                "SecretString": { "Fn::Join": [self.delimiter, parts] }
            }
        })
    }

    /// The value the row's expression resolves to, composed here out of the same parts.
    fn expected_value(&self) -> String {
        let chunk = chunk();
        let resolved: Vec<String> = self.parts.iter().map(|part| part.resolved(&chunk)).collect();
        let joined = resolved.join(self.delimiter);
        assert_eq!(
            joined.len(),
            self.expected_bytes,
            "case {:?}: the row must compose {} bytes, got {}",
            self.case,
            self.expected_bytes,
            joined.len()
        );
        joined
    }

    /// The output key the row's ARN is published under.
    fn output_key(&self) -> String {
        format!("{}Arn", self.logical_id)
    }
}

/// The template declaring `rows`, publishing each secret's ARN as an output — "Ref returns
/// the ARN of the secret", which is the handle every Secrets Manager call takes.
fn template(rows: &[Row]) -> String {
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    for row in rows {
        resources.insert(row.logical_id.to_string(), row.declaration());
        outputs.insert(row.output_key(), json!({"Value": {"Ref": row.logical_id}}));
    }
    json!({
        "Parameters": { CHUNK_PARAMETER: {"Type": "String"} },
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

/// The `Parameters` every deployment here supplies: the one chunk the long rows are composed
/// from.
fn parameters() -> Vec<(String, String)> {
    vec![
        member("Parameters.member.1.ParameterKey", CHUNK_PARAMETER),
        member("Parameters.member.1.ParameterValue", &chunk()),
    ]
}

/// `GetSecretValue` for one secret at one staging label.
async fn get_secret_value(
    router: &MultiServiceRouter,
    secret_id: &str,
    stage: &str,
) -> (u16, Value) {
    secretsmanager(
        router,
        "GetSecretValue",
        &json!({"SecretId": secret_id, "VersionStage": stage}),
    )
    .await
}

/// Assert the served value is the composed one, reporting sizes and the first byte that
/// differs rather than two payloads.
fn assert_served_value(case: &str, expected: &str, actual: &str) {
    if expected == actual {
        return;
    }
    let first_difference = expected
        .as_bytes()
        .iter()
        .zip(actual.as_bytes())
        .position(|(wanted, got)| wanted != got);
    panic!(
        "case {case:?}: expected the served value to be the {} bytes the expression resolves \
         to, got {} bytes (first differing byte at {first_difference:?})",
        expected.len(),
        actual.len()
    );
}

/// The `VersionStages` an answer carries.
fn version_stages(answered: &Value) -> Vec<String> {
    answered
        .get("VersionStages")
        .and_then(Value::as_array)
        .map(|stages| {
            stages
                .iter()
                .filter_map(|stage| stage.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_joined_secret_value_is_served_whole_by_the_service_that_holds_it() {
    let router = router();
    let rows = rows();
    let (status_code, body) =
        create_stack(&router, STACK, &template(&rows), &parameters()).await;
    assert_eq!(
        status_code, 200,
        "CreateStack must answer 200, got {status_code} {body}"
    );
    let described = poll_to_terminal(&router, "the stack", STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "expected the create to complete, got {described}"
    );

    for row in &rows {
        let case = row.case;
        let expected = row.expected_value();
        let published = output_value(&described, &row.output_key())
            .unwrap_or_else(|| panic!("case {case:?}: the stack published no ARN in {described}"));

        let (status_code, answered) = get_secret_value(&router, &published, AWSCURRENT).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected the current value of the stack's secret to be served, got \
             {status_code} {answered}"
        );
        let served = answered
            .get("SecretString")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no SecretString in the answer"));
        assert_served_value(case, &expected, served);

        let stages = version_stages(&answered);
        assert!(
            stages.iter().any(|stage| stage == AWSCURRENT),
            "case {case:?}: expected {AWSCURRENT} among the version's stages, got {stages:?}"
        );
        let version_id = answered
            .get("VersionId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !version_id.is_empty(),
            "case {case:?}: expected the served version to carry an id, got {version_id:?}"
        );
        assert_eq!(
            answered.get("ARN").and_then(Value::as_str),
            Some(published.as_str()),
            "case {case:?}: expected the answer to name the ARN the stack published \
             ({published:?}), got {answered:?}"
        );

        // The same whole value for the secret addressed by its NAME, the other handle a
        // `SecretId` takes, and with no stage named at all — "AWSCURRENT" is the default.
        let (status_code, by_name) = secretsmanager(
            &router,
            "GetSecretValue",
            &json!({"SecretId": row.secret_name}),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: expected the secret to answer by name too, got {status_code} \
             {by_name}"
        );
        let served_by_name = by_name
            .get("SecretString")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no SecretString in the answer by name"));
        assert_served_value(case, &expected, served_by_name);
    }
}

#[tokio::test]
async fn a_joined_value_past_the_members_maximum_is_refused_by_the_owning_service() {
    let router = router();
    let row = refused_row();
    let case = row.case;
    // The composition is the one the rule is about: one byte past what the member admits.
    assert_eq!(
        row.expected_value().len(),
        SECRET_STRING_MAX_BYTES + 1,
        "case {case:?}: the row must compose one byte past the member's maximum"
    );
    let rows = [row.clone()];
    let (status_code, body) = create_stack(
        &router,
        REFUSED_STACK,
        &template(&rows),
        &parameters(),
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
    );
    let described = poll_to_terminal(&router, case, REFUSED_STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some("ROLLBACK_COMPLETE"),
        "case {case:?}: expected the create to fail and roll back, got {described}"
    );

    // The resource's own diagnosis is the owning service's refusal, word for word.
    let reason = resource_event_reason(&router, REFUSED_STACK, row.logical_id, "CREATE_FAILED").await;
    let expected = too_long_sentence();
    assert!(
        reason.contains(&expected),
        "case {case:?}: expected the resource's failure to carry {expected:?}, got {reason:?}"
    );
    assert!(
        reason.contains(INVALID_REQUEST),
        "case {case:?}: expected the failure to be classed {INVALID_REQUEST:?}, got {reason:?}"
    );

    // Nothing of the refused secret is left: the rollback holds no secret under its name.
    let (status_code, answered) = secretsmanager(
        &router,
        "DescribeSecret",
        &json!({"SecretId": row.secret_name}),
    )
    .await;
    assert_eq!(
        status_code, 400,
        "case {case:?}: expected no secret under the refused name, got {status_code} {answered}"
    );
    assert_eq!(
        error_code(case, &answered),
        "ResourceNotFoundException",
        "case {case:?}: expected the owning service to hold no such secret, got {answered}"
    );
}
