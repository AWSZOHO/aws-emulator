// SPDX-License-Identifier: CC0-1.0

//! How a CodeBuild build's run comes out across the one emulator: that it ENDS, and how the
//! objects it put in the account's object store are SEALED.
//!
//! RULE 1: a build is a terminal-state resource — whatever its buildspec declares, and however
//! many builds of one project are started together, each of them reaches a terminal
//! `buildStatus` and reports `buildComplete` true, with the report runs its `reports` section
//! declared and the objects its `artifacts` section declared in place.
//!
//! RULE 2: a build's output artifacts are encrypted with the KMS key the build runs with —
//! `Project$encryptionKey` ("if you don't specify a value, CodeBuild uses the managed CMK for
//! Amazon Simple Storage Service"), with `StartBuild$encryptionKeyOverride` applied over it —
//! so every object the upload writes carries server-side encryption with that key, and the
//! object store reports the key the reference resolved to whichever of its spellings the
//! project named. A destination that OPTS OUT (`ProjectArtifacts$encryptionDisabled`, "set to
//! true if you do not want your output artifacts encrypted") names no encryption at all, so
//! its objects take the bucket's own default instead; the opt-out is the DESTINATION's, so a
//! build that overrides it for its own run leaves the project's own destination as it was.
//!
//! Three crates have to agree for that to hold — CodeBuild runs the build, Amazon S3 holds
//! the object and records what it was stored under, and KMS resolves the key a reference
//! names — so the suite lives here rather than in the CodeBuild crate, exactly as
//! `codebuild_s3_build_output.rs` does for the destination a build uploads to.
//!
//! The rows span what the rule generalises over: a project that names no key at all (the
//! account's managed key for the object store), one that names a customer key by its ARN, one
//! that names the same key by an ALIAS, a destination that opts out, and a build that
//! overrides the flag the project stored.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// How long a row waits for the transition the clock owes a build, and how long one poll
/// pauses before asking again. Generous on purpose: what is waited for is the CONDITION (the
/// build reporting itself complete), never an elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The `ServerSideEncryption` value an object encrypted with a KMS key reports, and the one
/// the bucket's own default gives an object that named none (`ServerSideEncryption`: AES256 |
/// aws:kms | aws:kms:dsse).
const SSE_KMS: &str = "aws:kms";
/// See [`SSE_KMS`].
const SSE_S3_MANAGED: &str = "AES256";

/// The emulator with the services this suite exercises, on ONE engine exactly as the router
/// mounts them, with request authentication off so each call carries a credential scope
/// (naming the Region and the service) without a computed signature.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// Dispatch one request addressed to `signing_name`, the way a signed SDK call is.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: Bytes,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = router
        .dispatch(request.body(body).expect("a well-formed request"))
        .await;
    (response.status().as_u16(), response.into_body().to_vec())
}

/// One awsJson1_1 call to CodeBuild, answered with the HTTP status and the JSON body.
async fn codebuild(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(router, "codebuild", "CodeBuild_20161006", operation, body).await
}

/// One awsJson1_1 call to KMS, answered the same way.
async fn kms(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(router, "kms", "TrentService", operation, body).await
}

/// The one RPC call both services above are driven through.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let (status, bytes) = send(
        router,
        signing_name,
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1".to_string()),
            ("x-amz-target", format!("{target_prefix}.{operation}")),
        ],
        Bytes::from(serde_json::to_vec(&body).expect("the test body serializes")),
    )
    .await;
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `PUT /<bucket>` — S3's `CreateBucket`, naming the Region this suite is signed for.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    let (status, body) = send(
        router,
        "s3",
        "PUT",
        &format!("/{bucket}"),
        &[("content-type", "application/xml".to_string())],
        Bytes::from(format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
        )),
    )
    .await;
    assert_eq!(
        status,
        200,
        "setup: CreateBucket({bucket:?}) must succeed, got {status} / {}",
        String::from_utf8_lossy(&body)
    );
}

/// What S3 reports an object was stored under: its `ServerSideEncryption` and, for an object
/// under a KMS key, the key that object records.
async fn sealed_under(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> (String, Option<String>) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("HEAD")
        .uri(format!("https://{host}/{bucket}/{key}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "HeadObject({bucket}/{key}): expected the object to be there"
    );
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    (
        header("x-amz-server-side-encryption").unwrap_or_default(),
        header("x-amz-server-side-encryption-aws-kms-key-id"),
    )
}

/// Create an IAM role CodeBuild can assume and hand back its ARN: a project's `serviceRole`
/// is resolved against the account's IAM, so the role has to exist and trust the service.
async fn codebuild_role(router: &MultiServiceRouter, name: &str) -> String {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "codebuild.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let encoded = |raw: &str| {
        let mut out = String::new();
        for byte in raw.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    out.push(byte as char);
                }
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
        out
    };
    let (status, body) = send(
        router,
        "iam",
        "POST",
        "/",
        &[(
            "content-type",
            "application/x-www-form-urlencoded".to_string(),
        )],
        Bytes::from(format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={}&AssumeRolePolicyDocument={}",
            encoded(name),
            encoded(&document)
        )),
    )
    .await;
    let body = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "setup: CreateRole({name:?}) must succeed, got {status} / {body}"
    );
    let start = body.find("<Arn>").map(|at| at + 5).expect("a role ARN");
    let end = body[start..]
        .find("</Arn>")
        .map(|at| at + start)
        .expect("a role ARN");
    body[start..end].to_string()
}

/// Create a customer KMS key and an alias for it, answering `(key ARN, alias name)`.
async fn customer_key(router: &MultiServiceRouter, alias: &str) -> (String, String) {
    let (status, created) = kms(router, "CreateKey", json!({})).await;
    assert_eq!(
        status, 200,
        "setup: CreateKey must succeed, got {status} / {created}"
    );
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a key ARN, got {created}"))
        .to_string();
    let key_id = created["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let alias_name = format!("alias/{alias}");
    let (status, aliased) = kms(
        router,
        "CreateAlias",
        json!({"AliasName": alias_name, "TargetKeyId": key_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateAlias must succeed, got {status} / {aliased}"
    );
    (key_arn, alias_name)
}

/// Start a build of `project` with `overrides` and poll until it reports itself complete.
async fn settled_build(router: &MultiServiceRouter, project: &str, overrides: Value) -> Value {
    let mut request = json!({"projectName": project});
    if let (Value::Object(target), Value::Object(stated)) = (&mut request, &overrides) {
        for (name, value) in stated {
            target.insert(name.clone(), value.clone());
        }
    }
    let (status, started) = codebuild(router, "StartBuild", request).await;
    assert_eq!(
        status, 200,
        "StartBuild({project:?}): expected 200, got {status} / {started}"
    );
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("StartBuild({project:?}) must mint a build, got {started}"))
        .to_string();
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        let (status, read) = codebuild(router, "BatchGetBuilds", json!({"ids": [id.clone()]})).await;
        assert_eq!(
            status, 200,
            "BatchGetBuilds({id:?}): expected 200, got {status} / {read}"
        );
        last = read["builds"][0].clone();
        if last["buildComplete"] == json!(true) {
            return last;
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
    panic!("build {id} never reported itself complete; last read {last}")
}

/// A buildspec whose build phase writes one file and declares it as the artifact.
fn buildspec() -> String {
    [
        "version: 0.2",
        "phases:",
        "  build:",
        "    commands:",
        "      - \"printf '%s' sealed > result.txt\"",
        "artifacts:",
        "  files:",
        "    - result.txt",
    ]
    .join("\n")
}

/// Create a project writing to `bucket` under `path`, with `extra`'s members merged in.
async fn create_project(
    router: &MultiServiceRouter,
    name: &str,
    role_arn: &str,
    bucket: &str,
    artifacts: Value,
    extra: Value,
) {
    let mut body = json!({
        "name": name,
        "source": {"type": "NO_SOURCE", "buildspec": buildspec()},
        "artifacts": artifacts,
        "environment": {
            "type": "LINUX_CONTAINER",
            "image": "aws/codebuild/standard:7.0",
            "computeType": "BUILD_GENERAL1_SMALL",
        },
        "serviceRole": role_arn,
    });
    if let (Value::Object(members), Value::Object(stated)) = (&mut body, &extra) {
        for (member, value) in stated {
            members.insert(member.clone(), value.clone());
        }
    }
    let _ = bucket;
    let (status, created) = codebuild(router, "CreateProject", body).await;
    assert_eq!(
        status, 200,
        "setup: CreateProject({name:?}) must succeed, got {status} / {created}"
    );
}

/// RULE 1: every build of one project reaches a terminal status, including builds started
/// together whose declared artifacts land at the SAME key, and each of them mints the report
/// run its buildspec declared.
#[tokio::test(flavor = "multi_thread")]
async fn builds_started_together_each_reach_a_terminal_status() {
    let router = emulator();
    let role = codebuild_role(&router, "terminal-status-role").await;
    create_bucket(&router, "terminal-artifacts").await;

    let (status, group) = codebuild(
        &router,
        "CreateReportGroup",
        json!({
            "name": "terminal-reports",
            "type": "TEST",
            "exportConfig": {"exportConfigType": "NO_EXPORT"},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateReportGroup must succeed, got {status} / {group}"
    );
    let group_arn = group["reportGroup"]["arn"]
        .as_str()
        .expect("a report group ARN")
        .to_string();

    let document = r#"<testsuite name="suite"><testcase classname="pkg.Case" name="passes" time="1"/></testsuite>"#;
    // The specification travels in its JSON form, which YAML 1.2 reads as well: the document
    // the build writes carries quotes of its own, which a hand-written YAML scalar would have
    // to escape.
    let buildspec = json!({
        "version": 0.2,
        "phases": {"build": {"commands": [
            "mkdir -p results",
            format!("printf '%s' '{document}' > results/junit.xml"),
            "printf '%s' sealed > result.txt",
        ]}},
        "artifacts": {"files": ["result.txt"]},
        "reports": {group_arn.clone(): {
            "files": ["junit.xml"],
            "base-directory": "results",
            "file-format": "JUNITXML",
        }},
    })
    .to_string();

    let (status, created) = codebuild(
        &router,
        "CreateProject",
        json!({
            "name": "terminal-project",
            "source": {"type": "NO_SOURCE", "buildspec": buildspec},
            // No namespace and no packaging, so both builds land at the one shared key.
            "artifacts": {"type": "S3", "location": "terminal-artifacts", "name": "shared"},
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": role,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateProject must succeed, got {status} / {created}"
    );

    // Both builds are started TOGETHER, so neither waits for the other to be asked for.
    let (first, second) = tokio::join!(
        settled_build(&router, "terminal-project", json!({})),
        settled_build(&router, "terminal-project", json!({})),
    );
    for (index, settled) in [first, second].into_iter().enumerate() {
        assert_eq!(
            settled["buildStatus"],
            json!("SUCCEEDED"),
            "build {index}: expected a terminal SUCCEEDED, got {settled}"
        );
        assert_eq!(
            settled["buildComplete"],
            json!(true),
            "build {index}: a build that ended reports itself complete, got {settled}"
        );
        assert_eq!(
            settled["currentPhase"],
            json!("COMPLETED"),
            "build {index}: a build that ended sits in its terminal phase, got {settled}"
        );
        assert_eq!(
            settled["reportArns"].as_array().map(Vec::len),
            Some(1),
            "build {index}: the report run its buildspec declared must be minted, got {settled}"
        );
    }
    // The objects both builds declared are at the one key they share.
    let (algorithm, _) = sealed_under(&router, "terminal-artifacts", "shared/result.txt").await;
    assert_eq!(
        algorithm, SSE_KMS,
        "the artifact both builds wrote must be in the store, sealed under the key they ran \
         with"
    );
}

/// RULE 2: every object a build's upload writes is sealed under the key the build runs with,
/// and a destination that opts out of encryption takes the bucket's own default instead.
#[tokio::test]
async fn a_builds_artifacts_are_sealed_under_the_key_it_runs_with() {
    let router = emulator();
    let role = codebuild_role(&router, "artifact-encryption-role").await;
    create_bucket(&router, "sealed-artifacts").await;
    let (key_arn, alias_name) = customer_key(&router, "artifact-encryption").await;

    /// One row: the case, the project's `encryptionKey`, the `artifacts` it stores, the key
    /// under which the object must be sealed (`None` for the bucket's own default), and the
    /// path the artifact lands under.
    type Row = (&'static str, Option<String>, Value, Option<String>, &'static str);
    let rows: Vec<Row> = vec![
        (
            "a project naming no key at all, which runs with the account's managed key",
            None,
            json!({"type": "S3", "location": "sealed-artifacts", "path": "managed", "name": "/"}),
            // The managed key of the object store, whose ARN the store resolves for itself:
            // the row asserts the ALGORITHM alone, since the key is the account's rather than
            // one this test created.
            Some(String::new()),
            "managed/result.txt",
        ),
        (
            "a project naming a customer key by its ARN",
            Some(key_arn.clone()),
            json!({"type": "S3", "location": "sealed-artifacts", "path": "by-arn", "name": "/"}),
            Some(key_arn.clone()),
            "by-arn/result.txt",
        ),
        (
            "a project naming the same key by its ALIAS",
            Some(alias_name.clone()),
            json!({"type": "S3", "location": "sealed-artifacts", "path": "by-alias", "name": "/"}),
            Some(key_arn.clone()),
            "by-alias/result.txt",
        ),
        (
            "a destination that opts out of encryption",
            Some(key_arn.clone()),
            json!({
                "type": "S3",
                "location": "sealed-artifacts",
                "path": "opted-out",
                "name": "/",
                "encryptionDisabled": true,
            }),
            None,
            "opted-out/result.txt",
        ),
    ];

    for (index, (case, encryption_key, artifacts, sealed, key)) in rows.into_iter().enumerate() {
        let project = format!("sealed-project-{index:02}");
        let extra = match encryption_key {
            Some(named) => json!({"encryptionKey": named}),
            None => json!({}),
        };
        create_project(
            &router,
            &project,
            &role,
            "sealed-artifacts",
            artifacts,
            extra,
        )
        .await;
        let settled = settled_build(&router, &project, json!({})).await;
        assert_eq!(
            settled["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build writing its artifact must succeed, got {settled}"
        );

        let (algorithm, recorded) = sealed_under(&router, "sealed-artifacts", key).await;
        match sealed {
            Some(expected_key) if expected_key.is_empty() => {
                assert_eq!(
                    algorithm, SSE_KMS,
                    "case {case:?}: expected the object under KMS encryption, got \
                     {algorithm:?}/{recorded:?}"
                );
                assert!(
                    recorded.is_some(),
                    "case {case:?}: an object under KMS records the key it was sealed with, \
                     got {recorded:?}"
                );
            }
            Some(expected_key) => {
                assert_eq!(
                    (algorithm.as_str(), recorded.as_deref()),
                    (SSE_KMS, Some(expected_key.as_str())),
                    "case {case:?}: expected the object sealed under {expected_key:?}"
                );
            }
            None => {
                assert_eq!(
                    algorithm, SSE_S3_MANAGED,
                    "case {case:?}: a destination that opted out takes the bucket's own \
                     default, got {algorithm:?}/{recorded:?}"
                );
            }
        }
    }
}

/// RULE 2, for the override: the opt-out belongs to the DESTINATION a build runs with, so a
/// build that overrides it writes its own objects under the bucket's default while the
/// project's own destination keeps encrypting.
#[tokio::test]
async fn a_build_that_overrides_the_opt_out_leaves_the_projects_destination_encrypting() {
    let router = emulator();
    let role = codebuild_role(&router, "artifact-override-role").await;
    create_bucket(&router, "override-artifacts").await;
    let (key_arn, _) = customer_key(&router, "artifact-override").await;

    create_project(
        &router,
        "override-project",
        &role,
        "override-artifacts",
        json!({
            "type": "S3",
            "location": "override-artifacts",
            "path": "inherited",
            "name": "/",
        }),
        json!({"encryptionKey": key_arn.clone()}),
    )
    .await;

    // The build that inherits the project's destination: its object is sealed under the
    // project's key.
    let inherited = settled_build(&router, "override-project", json!({})).await;
    assert_eq!(
        inherited["buildStatus"],
        json!("SUCCEEDED"),
        "the inheriting build must succeed, got {inherited}"
    );
    assert_eq!(
        sealed_under(&router, "override-artifacts", "inherited/result.txt").await,
        (SSE_KMS.to_string(), Some(key_arn.clone())),
        "the inheriting build's object must be sealed under the project's key"
    );

    // The build that overrides the destination, opting out: its own object takes the
    // bucket's default, and nothing about the project's destination changed.
    let overridden = settled_build(
        &router,
        "override-project",
        json!({"artifactsOverride": {
            "type": "S3",
            "location": "override-artifacts",
            "path": "overridden",
            "name": "/",
            "encryptionDisabled": true,
        }}),
    )
    .await;
    assert_eq!(
        overridden["buildStatus"],
        json!("SUCCEEDED"),
        "the overriding build must succeed, got {overridden}"
    );
    assert_eq!(
        sealed_under(&router, "override-artifacts", "overridden/result.txt")
            .await
            .0,
        SSE_S3_MANAGED,
        "the overriding build's object takes the bucket's own default"
    );

    let (status, read) = codebuild(
        &router,
        "BatchGetProjects",
        json!({"names": ["override-project"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects: expected 200, got {status} / {read}"
    );
    assert_eq!(
        read["projects"][0]["artifacts"]["encryptionDisabled"],
        json!(false),
        "the override is the BUILD's, so the project's destination keeps encrypting, got \
         {read}"
    );
}
