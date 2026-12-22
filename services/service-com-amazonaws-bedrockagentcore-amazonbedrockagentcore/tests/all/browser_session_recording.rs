// SPDX-License-Identifier: CC0-1.0

//! The RECORDING a terminated browser session leaves behind is DELIVERED into the Amazon S3
//! destination the browser is configured with, under the permissions in force on its
//! execution role.
//!
//! THE RULE under test: a browser whose `recording` configuration enables recording and
//! names an Amazon S3 location has every session it ran delivered under that location, keyed
//! by the session — so a client that stopped a session finds its recording there — and the
//! delivery is made only where the permissions in force on the browser's execution role
//! allow the write, so a destination outside that role's grant stays empty. A browser that
//! enables no recording, or names no destination, has nothing to deliver.
//!
//! What is delivered is the session this plane really held: the session's own record (the
//! browser it ran on, both instants, the time-to-live and viewport it ran under, and the
//! actions `InvokeBrowser` really performed on it) and the session's screen as the same
//! renderer that serves a `screenshot` action encodes it.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, with the AgentCore CONTROL plane (which owns browsers), Amazon S3 (which holds the
//! destination) and IAM (which holds the role's permissions) mounted beside this service on
//! ONE engine — what the assembled emulator is — and reads the delivered objects back
//! through object storage's own front door.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcorecontrol;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

/// The Region every request in this suite is signed for, which is the Region of the object
/// store the recording is delivered into. Not `us-east-1`, so the endpoint the delivery is
/// addressed at is the one the REQUEST named rather than the object store's default.
const REGION: &str = "us-west-2";

/// The bucket every destination in this suite names.
const BUCKET: &str = "agentcore-session-recordings";

/// The prefix the execution role of every granted row may write under.
const GRANTED_PREFIX: &str = "granted/";

/// The inline policy name a granted role carries, as `iam:PutRolePolicy` stores one.
const POLICY_NAME: &str = "recording-grant";

/// The service principal an AgentCore execution role's trust policy has to admit, so a role
/// this suite records is one the control plane can resolve for a browser create.
const AGENTCORE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// The objects one session's recording consists of, under the session's own path.
const METADATA_OBJECT: &str = "metadata.json";
const SCREEN_OBJECT: &str = "screen.png";

/// The header `InvokeBrowser` binds its `sessionId` to.
const BROWSER_SESSION_HEADER: &str = "x-amzn-browser-session-id";

/// This emulator: the data plane with the control plane, object storage and IAM beside it on
/// one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn assembled() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(agentcorecontrol::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// One request to an AgentCore plane, signed for [`REGION`] under the signing name both
    /// planes claim.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://bedrock-agentcore.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                     bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One path-style request to object storage's own front door. The credential scope names
    /// `s3`, which is what the router claims on.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, bytes::Bytes) {
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                     SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().clone())
    }

    /// Create [`BUCKET`], so a destination naming it is one object storage holds.
    async fn given_bucket(&self) {
        let (created, _) = self
            .s3(
                "PUT",
                &format!("/{BUCKET}"),
                format!(
                    "<CreateBucketConfiguration \
                     xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                     <LocationConstraint>{REGION}</LocationConstraint>\
                     </CreateBucketConfiguration>"
                )
                .as_bytes(),
            )
            .await;
        assert!(
            created == 200 || created == 409,
            "seeding s3://{BUCKET}: expected 200 or 409 from CreateBucket, got {created}"
        );
    }

    /// Every key of [`BUCKET`] that starts with `prefix`, read back through object storage.
    async fn keys_under(&self, prefix: &str) -> Vec<String> {
        let (status, body) = self
            .s3("GET", &format!("/{BUCKET}?list-type=2&prefix={prefix}"), &[])
            .await;
        assert_eq!(
            status, 200,
            "listing s3://{BUCKET}/{prefix}: expected 200 from ListObjectsV2, got {status}"
        );
        String::from_utf8_lossy(&body)
            .split("<Key>")
            .skip(1)
            .filter_map(|tail| tail.split_once("</Key>"))
            .map(|(key, _)| key.to_string())
            .collect()
    }

    /// The bytes object storage holds at `key`.
    async fn object(&self, key: &str) -> bytes::Bytes {
        let (status, body) = self.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
        assert_eq!(
            status, 200,
            "reading s3://{BUCKET}/{key}: expected 200 from GetObject, got {status}"
        );
        body
    }

    /// Record the role `name` as `iam:CreateRole` records it, granting `s3:PutObject` under
    /// `granted` of [`BUCKET`], and hand back its ARN.
    ///
    /// The role carries a trust policy admitting the AgentCore service principal, because a
    /// browser RUNS AS the role its create names: the control plane resolves that role
    /// against IAM before it stores a browser, so a fixture role that describes what the
    /// role may DO has to be one the service can take on in the first place.
    fn given_role(&self, name: &str, granted: &str) -> String {
        let role_arn = format!(
            "arn:aws:iam::{}:role/{name}",
            ::engine::emulator_account_id()
        );
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": AGENTCORE_PRINCIPAL},
                "Action": "sts:AssumeRole",
            }],
        });
        let store = iam::service_state(&*self.engine).expect("the IAM store of this engine");
        let mut store = store.lock();
        store.roles.insert(
            iam::name_key(name),
            Role {
                path: "/".to_string(),
                role_name: name.to_string(),
                role_id: format!("AROAPROBE{name}"),
                arn: role_arn.clone(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: Some(trust.to_string()),
                description: None,
                max_session_duration: None,
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        store.role_inline_policies.insert(
            iam::name_key(name),
            BTreeMap::from([(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "s3:PutObject",
                            "Resource": format!("arn:aws:s3:::{BUCKET}/{granted}*"),
                        }],
                    })
                    .to_string(),
                },
            )]),
        );
        role_arn
    }

    /// Take every permissions policy off the role `name`, as `iam:DeleteRolePolicy` does, so
    /// a grant that stood when the browser was created no longer stands when its session is
    /// stopped.
    fn revoke_role(&self, name: &str) {
        let store = iam::service_state(&*self.engine).expect("the IAM store of this engine");
        store
            .lock()
            .role_inline_policies
            .remove(&iam::name_key(name));
    }

    /// Create one browser through the control plane that owns browsers, with `extra` beyond
    /// its two `@required` members, and hand back the `browserId` it minted.
    async fn given_browser(&self, name: &str, extra: Value) -> String {
        let mut body = json!({"name": name, "networkConfiguration": {"networkMode": "PUBLIC"}});
        for (member, value) in extra.as_object().expect("the row's members are an object") {
            body[member] = value.clone();
        }
        let (status, created) = self.call("PUT", "/browsers", Some(body)).await;
        assert_eq!(
            status, 202,
            "the fixture browser must be created, got {status} with {created}"
        );
        created["browserId"]
            .as_str()
            .expect("the create reports a browserId")
            .to_string()
    }

    /// `StartBrowserSession`: `PUT /browsers/{browserIdentifier}/sessions/start`.
    async fn start_session(&self, browser: &str) -> String {
        let (status, started) = self
            .call(
                "PUT",
                &format!("/browsers/{browser}/sessions/start"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "the fixture session must start, got {status} with {started}"
        );
        started["sessionId"]
            .as_str()
            .expect("the start reports a sessionId")
            .to_string()
    }

    /// `StopBrowserSession`: `PUT /browsers/{browserIdentifier}/sessions/stop?sessionId=…`.
    async fn stop_session(&self, browser: &str, session: &str) -> (u16, Value) {
        self.call(
            "PUT",
            &format!("/browsers/{browser}/sessions/stop?sessionId={session}"),
            None,
        )
        .await
    }

    /// `InvokeBrowser`: `POST /browsers/{browserIdentifier}/sessions/invoke`, with the
    /// session on its own header, so a row can leave real work on the session the recording
    /// then states.
    async fn invoke(&self, browser: &str, session: &str, action: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!(
                "https://bedrock-agentcore.{REGION}.amazonaws.com\
                 /browsers/{browser}/sessions/invoke"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                     bedrock-agentcore/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", "application/json")
            .header(BROWSER_SESSION_HEADER, session)
            .body(bytes::Bytes::from(json!({"action": action}).to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }
}

/// The recording configuration a browser is created with for a destination under `prefix`.
fn recording(prefix: &str, enabled: bool) -> Value {
    json!({"recording": {
        "enabled": enabled,
        "s3Location": {"bucket": BUCKET, "prefix": prefix},
    }})
}

/// A stopped session's recording is delivered under the destination prefix its browser
/// names, keyed by the session, and states what that session really was.
///
/// The rows differ along what the rule generalises over: how much work the session did
/// before it was stopped (none, and a session clicked and typed into), which is what the
/// delivered record has to state.
#[tokio::test]
async fn a_stopped_sessions_recording_is_delivered_under_the_granted_prefix() {
    // (case, the clicks the session takes, the text typed into it)
    let rows: [(&str, i32, &str); 2] = [
        ("a session that did nothing", 0, ""),
        ("a session clicked and typed into", 2, "hello"),
    ];
    for (index, (case, clicks, typed)) in rows.into_iter().enumerate() {
        let emulator = Emulator::assembled();
        emulator.given_bucket().await;
        let role = format!("BrowserRecordingRole{index}");
        let role_arn = emulator.given_role(&role, GRANTED_PREFIX);
        let mut extra = recording(GRANTED_PREFIX, true);
        extra["executionRoleArn"] = json!(role_arn);
        let browser = emulator
            .given_browser(&format!("recorded_browser{index}"), extra)
            .await;
        let session = emulator.start_session(&browser).await;

        if clicks > 0 {
            let (status, performed) = emulator
                .invoke(
                    &browser,
                    &session,
                    json!({"mouseClick": {
                        "x": 10, "y": 20, "button": "LEFT", "clickCount": clicks,
                    }}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the click must be performed, got {status} with {performed}"
            );
        }
        if !typed.is_empty() {
            let (status, performed) = emulator
                .invoke(&browser, &session, json!({"keyType": {"text": typed}}))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the text must be typed, got {status} with {performed}"
            );
        }

        let (status, stopped) = emulator.stop_session(&browser, &session).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the session must stop, got {status} with {stopped}"
        );

        // The recording stands under the destination prefix, keyed by the session.
        let delivered = emulator.keys_under(GRANTED_PREFIX).await;
        let metadata_key = format!("{GRANTED_PREFIX}{session}/{METADATA_OBJECT}");
        let screen_key = format!("{GRANTED_PREFIX}{session}/{SCREEN_OBJECT}");
        assert!(
            delivered.contains(&metadata_key) && delivered.contains(&screen_key),
            "case {case:?}: expected the session's recording under {GRANTED_PREFIX:?}, got \
             {delivered:?}"
        );

        // And it states the session this plane really held.
        let recorded: Value = serde_json::from_slice(&emulator.object(&metadata_key).await)
            .expect("the delivered record is JSON");
        assert_eq!(
            recorded["sessionId"].as_str(),
            Some(session.as_str()),
            "case {case:?}: the record must name the session it is of, got {recorded}"
        );
        assert_eq!(
            recorded["browserIdentifier"].as_str(),
            Some(browser.as_str()),
            "case {case:?}: the record must name the browser the session ran on, got {recorded}"
        );
        assert_eq!(
            recorded["actions"]["clicks"].as_i64(),
            Some(i64::from(clicks)),
            "case {case:?}: the record must state the clicks really delivered, got {recorded}"
        );
        assert_eq!(
            recorded["actions"]["typedCharacters"].as_u64(),
            Some(u64::try_from(typed.chars().count()).expect("a character count is positive")),
            "case {case:?}: the record must state the characters really typed, got {recorded}"
        );
        // The screen is a real PNG: its signature is the format's own eight bytes.
        let screen = emulator.object(&screen_key).await;
        assert_eq!(
            screen.get(..8),
            Some(b"\x89PNG\r\n\x1a\n".as_slice()),
            "case {case:?}: the session's screen must be delivered as a PNG image, got {} \
             byte(s)",
            screen.len()
        );
    }
}

/// Nothing is delivered where the permissions in force do not allow the write, and nothing is
/// delivered for a browser that records nothing at all.
///
/// The rows differ along why there is no delivery: the role's grant no longer covers the
/// destination when the session ends, the browser's recording is not enabled, and the browser
/// names no recording configuration at all.
#[tokio::test]
async fn no_recording_is_delivered_where_the_browser_records_nothing_or_may_not_write() {
    /// What one row configures and expects.
    struct Row {
        case: &'static str,
        /// The recording configuration the browser is created with.
        recording: Value,
        /// Whether the role's grant is revoked between the create and the stop.
        revoke: bool,
        /// The prefix the row asserts nothing was delivered under.
        prefix: &'static str,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "a grant that no longer covers the destination when the session ends",
            recording: recording(GRANTED_PREFIX, true),
            revoke: true,
            prefix: GRANTED_PREFIX,
        },
        Row {
            case: "a browser whose recording is not enabled",
            recording: recording(GRANTED_PREFIX, false),
            revoke: false,
            prefix: GRANTED_PREFIX,
        },
        Row {
            case: "a browser naming no recording configuration at all",
            recording: json!({}),
            revoke: false,
            prefix: "",
        },
    ];
    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::assembled();
        emulator.given_bucket().await;
        let role = format!("BrowserQuietRole{index}");
        let role_arn = emulator.given_role(&role, GRANTED_PREFIX);
        let mut extra = row.recording;
        extra["executionRoleArn"] = json!(role_arn);
        let browser = emulator
            .given_browser(&format!("quiet_browser{index}"), extra)
            .await;
        let session = emulator.start_session(&browser).await;
        if row.revoke {
            emulator.revoke_role(&role);
        }

        let (status, stopped) = emulator.stop_session(&browser, &session).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the session must stop whatever is delivered, got {status} with \
             {stopped}"
        );

        let delivered = emulator.keys_under(row.prefix).await;
        let under_session: Vec<&String> = delivered
            .iter()
            .filter(|key| key.contains(session.as_str()))
            .collect();
        assert!(
            under_session.is_empty(),
            "case {case:?}: nothing of the session may be delivered, got {under_session:?}"
        );
    }
}
