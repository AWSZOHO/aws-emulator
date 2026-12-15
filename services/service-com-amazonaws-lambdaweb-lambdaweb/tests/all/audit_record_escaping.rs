// SPDX-License-Identifier: CC0-1.0

//! What this service's audit records do with a value the REQUEST supplied.
//!
//! An operation that changes state writes one line of the trail, and the identifier it
//! records comes out of the request's own URI label. Those labels are constrained by
//! length and — for `resource` / `resourceArn` — by a pattern whose last class is
//! `[^/]+`, so the value can carry a control character: a line feed in it would end the
//! record early and let whatever follows read as a second one. Every such value is
//! therefore recorded in its escaped `Debug` form.
//!
//! Each test is a table: the rows differ along the character the identifier carries and
//! along the operation that records it, and the line feed of the issue's own report is
//! only one row. Only the rendered log output is read — the capturing subscriber below
//! is installed on the global dispatcher, which is where a `tracing` callsite caches its
//! interest, so it must be global rather than per-test.

use std::sync::Arc;

use serde_json::json;

use super::web_function_lifecycle::{build_config, percent_encoded, role_arn, Emulator};

/// The region every case signs with: the Region the function, and therefore its ARN, is
/// created in.
const REGION: &str = "us-east-1";

/// A `MakeWriter` appending every rendered log line into a shared buffer, so a test can
/// read back what the emulator traced.
#[derive(Clone)]
struct CaptureWriter(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for CaptureWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CaptureWriter {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// The one global capture buffer every trace of this test binary is rendered into.
static CAPTURED: std::sync::OnceLock<Arc<std::sync::Mutex<Vec<u8>>>> = std::sync::OnceLock::new();

/// Install the capturing subscriber once, and hand back the shared buffer.
fn captured() -> Arc<std::sync::Mutex<Vec<u8>>> {
    Arc::clone(CAPTURED.get_or_init(|| {
        let buffer = Arc::new(std::sync::Mutex::new(Vec::new()));
        // Only this crate's own traces are captured, at the level its audit records are
        // written at.
        let directive = format!("{}=info", env!("CARGO_PKG_NAME").replace('-', "_"));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(CaptureWriter(Arc::clone(&buffer)))
            .with_ansi(false)
            .with_env_filter(tracing_subscriber::EnvFilter::new(directive))
            .finish();
        // Ignored if another component of this binary already set one: either way a
        // subscriber is in force, which is what the callsite needs.
        let _ = tracing::subscriber::set_global_default(subscriber);
        buffer
    }))
}

/// Every captured line carrying `marker`.
fn lines_naming(buffer: &Arc<std::sync::Mutex<Vec<u8>>>, marker: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(
        &buffer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
    )
    .into_owned();
    text.lines()
        .filter(|line| line.contains(marker))
        .map(str::to_owned)
        .collect()
}

/// One row of the hostile-character table: what makes it different, the character the
/// identifier carries, and how an escaped rendering spells it.
struct Hostile {
    case: &'static str,
    raw: &'static str,
    escaped: &'static str,
}

/// The characters an identifier out of a URI label can carry: the model bounds
/// `resource` / `resourceArn` by `@length(1..256)` and the pattern
/// `^arn:[^:]+:lambda:[^:]+:\d{12}:web-function/[^/]+$` (source:
/// `smithy_query(query="operation", operation="TagResource")`), and the addressing
/// members of the delete paths by length alone — none of which excludes a control
/// character. Each row's `escaped` spelling is what `Debug` renders that character as.
const HOSTILE: [Hostile; 5] = [
    Hostile {
        case: "a line feed, which would end the record and let the rest read as another",
        raw: "\n",
        escaped: "\\n",
    },
    Hostile {
        case: "a carriage return",
        raw: "\r",
        escaped: "\\r",
    },
    Hostile {
        case: "a double quote, which would close a field's own quoting",
        raw: "\"",
        escaped: "\\\"",
    },
    Hostile {
        case: "a tab, which separates nothing a record states",
        raw: "\t",
        escaped: "\\t",
    },
    Hostile {
        case: "a backslash, which is how an escape itself begins",
        raw: "\\",
        escaped: "\\\\",
    },
];

/// A resource ARN that resolves to the stored function `name` while carrying `raw`
/// followed by `marker` in its partition field — the pattern's `[^:]+` admits both, and
/// only the Region, the account and the `web-function/<name>` segment take part in
/// resolving the function (`crate::state::addressed_function_key`).
fn hostile_resource_arn(name: &str, raw: &str, marker: &str) -> String {
    format!(
        "arn:aws{raw}{marker}:lambda:{REGION}:{account}:web-function/{name}",
        account = engine::EMULATOR_ACCOUNT_ID
    )
}

/// Create a web function with one revision and return its stored name.
async fn create_function(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .send(
            "PUT",
            "/web-functions",
            REGION,
            Some(json!({
                "functionName": name,
                "revisionConfig": {
                    "buildConfig": build_config("python3.13", "demo-bucket", "app.zip", None),
                    "serviceConfig": { "executionRoleArn": role_arn(name) },
                },
            })),
        )
        .await;
    assert_eq!(
        created.status, 202,
        "case {name:?}: CreateWebFunction expected 202, got {} with {:?}",
        created.status, created.body
    );
    name.to_string()
}

/// A resource-based policy document the policy language accepts, so a put is judged on
/// the rule under test rather than on its document.
fn policy_document() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": "111122223333" },
            "Action": "lambda:InvokeFunction",
        }],
    })
    .to_string()
}

/// Assert that the ONE audit record naming `marker` is a single line, is the record of
/// `operation`, and spells the hostile character escaped rather than raw.
fn assert_one_escaped_record(
    buffer: &Arc<std::sync::Mutex<Vec<u8>>>,
    case: &str,
    operation: &str,
    marker: &str,
    expected_fragment: &str,
) {
    let recorded = lines_naming(buffer, marker);
    assert_eq!(
        recorded.len(),
        1,
        "case {case:?} ({operation}): expected exactly one rendered line to carry \
         {marker:?}, got {} of them: {recorded:?}",
        recorded.len()
    );
    let line = &recorded[0];
    // The one line carrying the identifier is the whole record: an identifier that ended
    // its record early would leave the operation, and everything else the record states,
    // on the line before it.
    assert!(
        line.contains(operation),
        "case {case:?} ({operation}): expected the line carrying {marker:?} to be this \
         operation's whole record, got {line:?}"
    );
    assert!(
        line.contains(expected_fragment),
        "case {case:?} ({operation}): expected the identifier rendered escaped as \
         {expected_fragment:?}, got {line:?}"
    );
}

#[tokio::test]
async fn a_resource_identifier_out_of_a_uri_label_is_recorded_escaped() {
    // RULE: an audit record this service writes renders a value taken straight out of
    // the request — one the service's own validation does not confine to a safe
    // character set — in its escaped `Debug` form, so no caller-chosen identifier can end
    // the record early, forge a second one, or close a field's quoting. The rows differ
    // along the character the identifier carries and along the operation that records
    // it; the four operations that take a `resource` / `resourceArn` label and the
    // delete that takes a `functionName` label all answer to it.
    let buffer = captured();
    let emulator = Emulator::new();

    for (index, hostile) in HOSTILE.iter().enumerate() {
        let Hostile { case, raw, escaped } = hostile;
        let name = create_function(&emulator, &format!("auditfn{index}")).await;

        // Every operation that records a `resource` / `resourceArn` URI label, driven
        // with an ARN that resolves to the stored function and carries the hostile
        // character in a field resolution does not read.
        let paths: [(&str, &str, &str); 4] = [
            ("TagResource", "POST", "tags"),
            ("UntagResource", "DELETE", "tags"),
            ("PutResourcePolicy", "PUT", "resource-policy"),
            ("DeleteResourcePolicy", "DELETE", "resource-policy"),
        ];
        for (op_index, (operation, method, route)) in paths.iter().enumerate() {
            let marker = format!("auditmarker{index}x{op_index}");
            let arn = hostile_resource_arn(&name, raw, &marker);
            let encoded = percent_encoded(&arn);
            let (path, body, expected_status) = match *operation {
                "TagResource" => (
                    format!("/{route}/{encoded}"),
                    Some(json!({ "Tags": { "audit": "escaped" } })),
                    204,
                ),
                "UntagResource" => (format!("/{route}/{encoded}?tagKeys=audit"), None, 204),
                "PutResourcePolicy" => (
                    format!("/{route}/{encoded}"),
                    Some(json!({ "Policy": policy_document() })),
                    200,
                ),
                _ => (format!("/{route}/{encoded}"), None, 204),
            };
            let reply = emulator.send(method, &path, REGION, body).await;
            assert_eq!(
                reply.status, expected_status,
                "case {case:?} ({operation}): expected HTTP {expected_status} so the state \
                 change is recorded at all, got {} with {:?}",
                reply.status, reply.body
            );
            assert_one_escaped_record(
                &buffer,
                case,
                operation,
                &marker,
                &format!("aws{escaped}{marker}"),
            );
        }

        // The same rule on the delete paths, whose `functionName` label is bounded by
        // length alone: a name that names no stored function settles as the idempotent
        // success and is recorded all the same.
        let marker = format!("auditmarker{index}xdelete");
        let absent = format!("absent{raw}{marker}");
        let deleted = emulator
            .send(
                "DELETE",
                &format!("/web-functions/{}", percent_encoded(&absent)),
                REGION,
                None,
            )
            .await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?} (DeleteWebFunction): expected HTTP 204 for a name that names no \
             stored function, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_one_escaped_record(
            &buffer,
            case,
            "DeleteWebFunction",
            &marker,
            &format!("absent{escaped}{marker}"),
        );
    }
}
