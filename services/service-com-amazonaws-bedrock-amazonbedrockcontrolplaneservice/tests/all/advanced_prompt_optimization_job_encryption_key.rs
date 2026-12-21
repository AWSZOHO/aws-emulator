// SPDX-License-Identifier: CC0-1.0

//! The customer managed KMS key an advanced prompt optimization job names, asserted end to
//! end with this emulator's own AWS KMS — and, where a row is about the ORDER the request's
//! pre-conditions are read in, its own Amazon S3 — mounted beside the control plane on one
//! engine, the way the assembled emulator runs them.
//!
//! # The rule
//!
//! `encryptionKeyArn` is "the ARN of the KMS key used for encrypting the output data"
//! (`smithy_query(query="operation",operation="CreateAdvancedPromptOptimizationJob")`), so a
//! job that names one encrypts what it writes under that key: it asks the key for a data key
//! and decrypts with it. The member's `@length` and `@pattern` can say only that a value is
//! shaped like a key ARN, never that AWS KMS would perform either operation with the key it
//! names — that is a pre-condition on a resource the key service owns. A submission naming a
//! key AWS KMS would perform no cryptographic operation with therefore describes work that
//! can never be carried out, and is refused with the operation's modelled
//! `ValidationException` (`@httpError(400)`) stating the ACCESS the caller lacks, with no job
//! minted. The key is the FIRST pre-condition the submission is read against, ahead of the
//! Amazon S3 locations the same request names, so a request wrong in both is told about the
//! key.
//!
//! A refusal rests on what AWS KMS ANSWERED: an emulator assembled with no KMS to ask
//! establishes nothing about the key and admits the very submission the table refuses, which
//! [`a_key_nothing_answered_about_refuses_nothing`] pins.
//!
//! # What the table below generalises over
//!
//! The rows differ along why AWS KMS would not encrypt under the key — a key ARN nothing
//! created, a key it holds whose owner DISABLED it, a key whose deletion is scheduled, and
//! the key id of a held key spelled for a Region that holds no key — beside the rows it
//! admits: a key AWS KMS holds and performs operations with, and a submission naming no key
//! of its own, which Amazon Bedrock encrypts under an Amazon-owned key.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{error_code, label, Reply};

/// The Region every call here is signed for. Amazon S3 places a bucket created with no
/// `LocationConstraint` in `us-east-1`, so one Region label serves the object store, the key
/// service and the control plane alike.
const REGION: &str = "us-east-1";

/// A Region this suite mints no key in, so a key AWS KMS DOES hold is named by no key ARN
/// scoped to that Region.
const OTHER_REGION: &str = "us-west-2";

/// The canonical emulator account id every ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The `x-amz-target` prefix AWS KMS's awsJson1.1 operations are addressed by (`TrentService`,
/// that model's service shape), and the signing name it claims its requests under.
const KMS_SIGNING_NAME: &str = "kms";

/// The bucket the submissions below read their input from and write their results under.
const BUCKET: &str = "example-apo-encryption";

/// The sentence Amazon Bedrock refuses a customer managed key it could not encrypt a job's
/// output under with — written out here rather than read off the crate, so a re-wording fails
/// this suite instead of following it.
const INACCESSIBLE_KEY: &str = "You don't have sufficient access to the provided KMS key. Check \
                                that kms:GenerateDataKey and kms:Decrypt permissions are \
                                correctly configured and retry your request.";

/// A key id of the form AWS KMS issues — the 36 characters `KmsKeyArn`'s pattern spells as
/// `[a-zA-Z0-9-]{36}` — that no `CreateKey` here ever minted.
const NEVER_CREATED_KEY_ID: &str = "3c2d1e0f-66e5-4f9b-8a1c-9d8e7f6a5b43";

/// One emulator: this control plane and the services that own what its submissions name, on a
/// single shared engine behind the production router.
struct Emulator {
    router: MultiServiceRouter,
}

/// This service and AWS KMS: the key a submission names is a resource of THAT service, minted
/// through its own API, so what this control plane resolves `encryptionKeyArn` against is a
/// key AWS KMS really holds. Nothing answers about a bucket, so only the key decides a
/// submission.
fn emulator_with_keys() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(engine),
    );
    Emulator { router }
}

/// This service, AWS KMS and Amazon S3, so a submission is read against the key AND the
/// locations it names — which is what the ORDER of the two pre-conditions is asserted over.
fn emulator_with_keys_and_objects() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    Emulator { router }
}

/// This service alone: nothing answers about the key, which is the grounding half of the rule.
fn emulator_with_no_keys() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(engine));
    Emulator { router }
}

impl Emulator {
    /// One call to the service whose signing name is `signing_name`, signed for [`REGION`]
    /// the way an SDK signs it; the scope is what routes the request.
    async fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        target: Option<&str>,
    ) -> Reply {
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://{signing_name}.{REGION}.amazonaws.com{path}"
            ))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            );
        request = match target {
            Some(target) => request
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", target),
            None => request.header("content-type", "application/json"),
        };
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::from(body.unwrap_or_default()))
                    .expect("a well-formed request"),
            )
            .await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let header_error = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(|value| error_code(value).to_string());
        let body: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        let error = header_error.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(|value| error_code(value).to_string())
        });
        Reply {
            status,
            content_type,
            body,
            error,
        }
    }

    /// One control-plane call carrying a JSON body.
    async fn bedrock(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = body.map(|value| {
            serde_json::to_vec(&value).expect("a serializable control-plane request body")
        });
        self.call("bedrock", method, path, payload, None).await
    }

    /// One awsJson1.1 call to AWS KMS's own API.
    async fn kms(&self, operation: &str, body: Value) -> Reply {
        let payload = serde_json::to_vec(&body).expect("a serializable key-service request body");
        self.call(
            KMS_SIGNING_NAME,
            "POST",
            "/",
            Some(payload),
            Some(&format!("TrentService.{operation}")),
        )
        .await
    }

    /// `PUT /<bucket>` — `CreateBucket` — so a submission naming it names a bucket the object
    /// store holds.
    async fn given_bucket(&self) {
        let reply = self
            .call("s3", "PUT", &format!("/{BUCKET}"), Some(Vec::new()), None)
            .await;
        assert_eq!(
            reply.status, 200,
            "the bucket {BUCKET} must be created first, got {} {:?}",
            reply.status, reply.body
        );
    }

    /// Mint a key through AWS KMS's own `CreateKey`, answering the key id and key ARN KMS
    /// reports for it.
    async fn given_key(&self, case: &str) -> (String, String) {
        let reply = self.kms("CreateKey", json!({})).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: CreateKey must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        let metadata = reply.get("KeyMetadata");
        let read = |member: &str| {
            metadata
                .get(member)
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: CreateKey reported no {member}: {metadata:?}")
                })
                .to_string()
        };
        (read("KeyId"), read("Arn"))
    }

    /// Move a key AWS KMS holds into a state that admits no cryptographic use, through that
    /// service's OWN API.
    async fn given_key_state(&self, case: &str, operation: &str, key_id: &str, body: Value) {
        let mut body = body;
        body["KeyId"] = json!(key_id);
        let reply = self.kms(operation, body).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: {operation} must answer 200, got {} {:?}",
            reply.status, reply.body
        );
    }

    /// `CreateAdvancedPromptOptimizationJob` naming `encryption_key` (and none when the row
    /// carries none), over the input file and output prefix of [`BUCKET`].
    async fn create_job(&self, name: &str, encryption_key: Option<&str>) -> Reply {
        self.create_job_at(name, encryption_key, BUCKET).await
    }

    /// The same submission, over the locations of `bucket` — so a row can name a bucket the
    /// object store does not hold.
    async fn create_job_at(
        &self,
        name: &str,
        encryption_key: Option<&str>,
        bucket: &str,
    ) -> Reply {
        let mut body = json!({
            "jobName": name,
            "inputConfig": { "s3Uri": format!("s3://{bucket}/apo-input/templates.jsonl") },
            "outputConfig": { "s3Uri": format!("s3://{bucket}/apo-output/") },
            "modelConfigurations": [{ "modelId": "amazon.nova-lite-v1:0" }],
        });
        if let Some(key) = encryption_key {
            body["encryptionKeyArn"] = json!(key);
        }
        self.bedrock("POST", "/advanced-prompt-optimization-jobs", Some(body))
            .await
    }

    /// `GetAdvancedPromptOptimizationJob` on the job `identifier` names.
    async fn read_job(&self, identifier: &str) -> Reply {
        self.bedrock(
            "GET",
            &format!("/advanced-prompt-optimization-jobs/{}", label(identifier)),
            None,
        )
        .await
    }

    /// The `jobName` of every job `ListAdvancedPromptOptimizationJobs` reports, which is what
    /// shows a refused submission minted nothing.
    async fn listed_job_names(&self, case: &str) -> Vec<String> {
        let reply = self
            .bedrock("GET", "/advanced-prompt-optimization-jobs", None)
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the listing must be served, got {} {:?}",
            reply.status, reply.body
        );
        reply
            .get("jobSummaries")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|summary| {
                summary
                    .get("jobName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }
}

/// The key ARN of `key_id` at `region`'s endpoint, the one form `KmsKeyArn` admits.
fn key_arn(region: &str, key_id: &str) -> String {
    format!("arn:aws:kms:{region}:{ACCOUNT}:key/{key_id}")
}

/// The `message` a reply carries, asserting the status and the wire error code first.
fn refusal_message(case: &str, reply: &Reply) -> String {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    reply
        .get("message")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_key_kms_would_not_encrypt_under_is_refused_and_mints_nothing() {
    let emu = emulator_with_keys();
    let (held_id, held_arn) = emu.given_key("a key AWS KMS holds").await;
    let (disabled_id, disabled_arn) = emu.given_key("a disabled key").await;
    emu.given_key_state("a disabled key", "DisableKey", &disabled_id, json!({}))
        .await;
    let (doomed_id, doomed_arn) = emu.given_key("a key pending deletion").await;
    emu.given_key_state(
        "a key pending deletion",
        "ScheduleKeyDeletion",
        &doomed_id,
        json!({ "PendingWindowInDays": 7 }),
    )
    .await;

    // (case, the `encryptionKeyArn` the submission names, whether AWS KMS would encrypt
    // under it)
    let rows: Vec<(&str, Option<String>, bool)> = vec![
        ("a key AWS KMS holds", Some(held_arn.clone()), true),
        ("no key of the caller's own", None, true),
        (
            "a key ARN nothing created",
            Some(key_arn(REGION, NEVER_CREATED_KEY_ID)),
            false,
        ),
        ("a key its owner disabled", Some(disabled_arn), false),
        ("a key whose deletion is scheduled", Some(doomed_arn), false),
        (
            "the key id of a held key, in a Region that holds no key",
            Some(key_arn(OTHER_REGION, &held_id)),
            false,
        ),
    ];

    let mut accepted: Vec<String> = Vec::new();
    for (row, (case, encryption_key, usable)) in rows.into_iter().enumerate() {
        // `AdvancedPromptOptimizationJobName` is `^[a-zA-Z0-9][a-zA-Z0-9.+-]*$`, so the row's
        // prose is not its name: the row number names the job.
        let name = format!("apo-row-{row}");
        let reply = emu.create_job(&name, encryption_key.as_deref()).await;
        if usable {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a key AWS KMS would encrypt under admits the submission, got {} \
                 {:?}",
                reply.status, reply.body
            );
            // ROUND TRIP: the key the create was given is what a read of the job reports.
            let arn = reply.text("jobArn");
            let read = emu.read_job(&arn).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the minted job must read back, got {} {:?}",
                read.status, read.body
            );
            let reported = read.get("encryptionKeyArn");
            let expected = encryption_key
                .as_deref()
                .map_or(Value::Null, |key| json!(key));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the read to report {expected:?}, got {reported:?}"
            );
            accepted.push(name);
            continue;
        }
        let stated = refusal_message(case, &reply);
        assert_eq!(
            stated, INACCESSIBLE_KEY,
            "case {case:?}: expected {INACCESSIBLE_KEY:?}, got {stated:?}"
        );
        // The sentence is FIXED: no part of the request and no part of the answer AWS KMS
        // gave reaches it.
        assert!(
            !stated.contains(ACCOUNT) && !stated.contains("key/"),
            "case {case:?}: the sentence carries no part of the key the request named, got \
             {stated:?}"
        );
    }

    // Every refused submission minted nothing: the jobs this account holds are exactly the
    // ones the admitted rows created.
    let listed = emu.listed_job_names("after the table").await;
    let mut sorted = listed.clone();
    sorted.sort();
    accepted.sort();
    assert_eq!(
        sorted, accepted,
        "case \"after the table\": expected exactly the admitted jobs {accepted:?}, got {listed:?}"
    );
}

#[tokio::test]
async fn the_key_is_read_before_the_storage_locations() {
    let emu = emulator_with_keys_and_objects();
    let (_, held_arn) = emu.given_key("a key AWS KMS holds").await;
    let absent_key = key_arn(REGION, NEVER_CREATED_KEY_ID);
    // One bucket the object store holds, so a row naming another is refused for the bucket
    // rather than for an empty store.
    emu.given_bucket().await;

    // A submission wrong in BOTH its key and its bucket is refused on the KEY.
    let case = "an absent key and an absent bucket";
    let both = emu
        .create_job_at("apo-both-wrong", Some(&absent_key), "example-apo-absent")
        .await;
    let stated = refusal_message(case, &both);
    assert_eq!(
        stated, INACCESSIBLE_KEY,
        "case {case:?}: expected the key sentence {INACCESSIBLE_KEY:?}, got {stated:?}"
    );

    // The same submission with a key AWS KMS holds is refused for the bucket, so the location
    // pre-condition is still read — the key is read FIRST, not instead.
    let case = "a held key and an absent bucket";
    let bucket_only = emu
        .create_job_at("apo-bucket-wrong", Some(&held_arn), "example-apo-absent")
        .await;
    let stated = refusal_message(case, &bucket_only);
    assert_ne!(
        stated, INACCESSIBLE_KEY,
        "case {case:?}: a key AWS KMS holds is not what such a submission is refused for"
    );
    assert!(
        stated.contains("example-apo-absent"),
        "case {case:?}: expected the location it could not reach, got {stated:?}"
    );

    // And with both pre-conditions satisfied the submission is admitted, so neither refusal
    // above was of the request it was.
    let case = "a held key and a held bucket";
    let accepted = emu.create_job("apo-both-right", Some(&held_arn)).await;
    assert_eq!(
        accepted.status, 200,
        "case {case:?}: expected the submission to be admitted, got {} {:?}",
        accepted.status, accepted.body
    );
    let listed = emu.listed_job_names(case).await;
    assert_eq!(
        listed,
        vec!["apo-both-right".to_string()],
        "case {case:?}: only the admitted submission minted a job, got {listed:?}"
    );
}

#[tokio::test]
async fn a_key_nothing_answered_about_refuses_nothing() {
    // The GROUNDING half of the rule: with no AWS KMS mounted to ask, nothing is established
    // about the key, so the very submission the table refuses is admitted and reads back.
    let emu = emulator_with_no_keys();
    let absent_key = key_arn(REGION, NEVER_CREATED_KEY_ID);
    let case = "a key ARN nothing created, with no key service to ask";
    let reply = emu.create_job("apo-ungrounded", Some(&absent_key)).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: a refusal has to be grounded in what AWS KMS answered, got {} {:?}",
        reply.status, reply.body
    );
    let read = emu.read_job(&reply.text("jobArn")).await;
    assert_eq!(
        read.get("encryptionKeyArn"),
        json!(absent_key),
        "case {case:?}: the admitted job reports the key it was given, got {:?}",
        read.get("encryptionKeyArn")
    );
}
