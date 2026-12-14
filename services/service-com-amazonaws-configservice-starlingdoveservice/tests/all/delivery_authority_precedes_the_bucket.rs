// SPDX-License-Identifier: CC0-1.0

//! The ORDER in which `PutDeliveryChannel` decides the two things a delivery needs: the
//! AUTHORITY Config would deliver under, and the BUCKET it would deliver into.
//!
//! THE RULE: Config makes a delivery as its own service principal under the configuration
//! recorder's IAM role, so the ASSUME of that role is the first thing it decides — before
//! anything of the bucket the channel names is read. A role IAM will not let Config assume
//! withholds the whole delivery and is refused HTTP 400
//! `InsufficientDeliveryPolicyException`, worded after that assume, whether or not the bucket
//! the channel names exists; only once the role is settled is the bucket's EXISTENCE judged,
//! which is the separate HTTP 400 `NoSuchBucketException`. A refused put persists nothing.
//!
//! The rows span what the rule generalises over: whether this account's IAM holds a role the
//! Config service principal may assume (a role trusting it, a role trusting another
//! principal, a role IAM holds nothing under), and whether S3 holds the bucket the channel
//! names — all four combinations, so the ORDER of the two decisions is what the table reads
//! and not either decision on its own.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The Config service principal a recorder's role has to admit for Config to deliver under
/// it.
const CONFIG_PRINCIPAL: &str = "config.amazonaws.com";

/// Another service principal, which a role trusting it alone does not let Config in.
const OTHER_PRINCIPAL: &str = "cloudtrail.amazonaws.com";

/// The code a delivery Config could not make under the recorder's role is refused with.
const INSUFFICIENT_POLICY: &str = "InsufficientDeliveryPolicyException";

/// The code a channel naming a bucket S3 does not hold is refused with.
const NO_SUCH_BUCKET: &str = "NoSuchBucketException";

/// Config, IAM and Amazon S3 over ONE shared engine: the assume is put to IAM itself and the
/// bucket to S3 itself, both over the emulator's own in-process callback, so this table reads
/// the same two decisions a deployed emulator takes.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One Config call (`awsJson1_1`), answering the HTTP status and the parsed body.
    async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/config/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=deadbeef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("config.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// A Config call that must answer 200.
    async fn ok(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Create `bucket` through S3's own API, carrying no policy at all — which is the
    /// same-account setup a delivery is made into on the strength of the role's own grant.
    async fn create_bucket(&self, bucket: &str) {
        let s3 = aws_sdk_s3::Config::builder()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .region(aws_sdk_s3::config::Region::new(REGION.to_string()))
            .endpoint_url(format!("https://s3.{REGION}.amazonaws.com"))
            .force_path_style(true)
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_s3::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_s3::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_s3::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_s3::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_s3::Client::from_conf(s3)
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {bucket} must succeed, got {error:?}"));
    }

    /// Create `role_name` through IAM's own API, trusting `principal`, and answer the ARN
    /// IAM minted for it.
    async fn create_role(&self, role_name: &str, principal: &str) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": principal },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        service_common::iam_client::iam_client_through(&self.callback, REGION)
            .create_role()
            .role_name(role_name)
            .assume_role_policy_document(trust)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {role_name} must succeed, got {error:?}"))
            .role
            .expect("CreateRole answers the role")
            .arn
    }

    /// Embed a policy in `role_name` granting the two S3 calls a delivery makes, so a bucket
    /// carrying no policy of its own is delivered into on the strength of the role's own
    /// grant — the same-account setup that needs no bucket policy.
    async fn grant_delivery(&self, role_name: &str) {
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": ["s3:GetBucketAcl", "s3:PutObject"],
                "Resource": "*",
            }],
        })
        .to_string();
        service_common::iam_client::iam_client_through(&self.callback, REGION)
            .put_role_policy()
            .role_name(role_name)
            .policy_name("delivery")
            .policy_document(document)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("granting {role_name} the delivery must succeed, got {error:?}")
            });
    }
}

/// The error code one refused Config call carries.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The whole message one refused Config call carries.
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The sentence a delivery the recorder's role withholds is refused with: the bucket Config
/// could not deliver into and the role it could not assume.
fn unable_to_assume(bucket: &str, role: &str) -> String {
    format!("Insufficient delivery policy to s3 bucket: {bucket}, unable to assume role: {role}.")
}

/// The sentence a channel naming a bucket S3 does not hold is refused with.
fn no_such_bucket(bucket: &str) -> String {
    format!("No such s3 bucket with name '{bucket}'.")
}

/// What IAM holds for the recorder's role in one row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    /// A role trusting the Config service principal: the assume succeeds.
    TrustingConfig,
    /// A role trusting another service principal only: Config cannot assume it.
    TrustingAnother,
    /// No role at all under the name the recorder's ARN carries.
    Nothing,
}

/// RULE: the assume of the recorder's role is decided BEFORE the bucket is read, so a role
/// Config cannot assume refuses the put whether or not the bucket exists, and the bucket's
/// absence is reported only once the role is settled.
#[tokio::test]
async fn the_recorder_role_is_assumed_before_the_bucket_is_read() {
    // (case, what IAM holds for the role, whether S3 holds the bucket, the code expected)
    let rows: &[(&str, Held, bool, Option<&str>)] = &[
        (
            "a role Config cannot assume, over a bucket that does not exist",
            Held::TrustingAnother,
            false,
            Some(INSUFFICIENT_POLICY),
        ),
        (
            "a role Config cannot assume, over a bucket that does exist",
            Held::TrustingAnother,
            true,
            Some(INSUFFICIENT_POLICY),
        ),
        (
            "no role at all, over a bucket that does not exist",
            Held::Nothing,
            false,
            Some(INSUFFICIENT_POLICY),
        ),
        (
            "no role at all, over a bucket that does exist",
            Held::Nothing,
            true,
            Some(INSUFFICIENT_POLICY),
        ),
        (
            "a role Config can assume, over a bucket that does not exist",
            Held::TrustingConfig,
            false,
            Some(NO_SUCH_BUCKET),
        ),
        (
            "a role Config can assume, over a bucket that does exist",
            Held::TrustingConfig,
            true,
            None,
        ),
    ];

    for (index, (case, held, bucket_exists, expected)) in rows.iter().enumerate() {
        // One emulator per row, so no row's records explain another's.
        let emulator = Emulator::new();
        let role_name = format!("delivery-authority-role-{index}");
        let bucket = format!("delivery-authority-bucket-{index}");
        let channel = format!("delivery-authority-channel-{index}");

        let role = match held {
            Held::TrustingConfig => {
                let arn = emulator.create_role(&role_name, CONFIG_PRINCIPAL).await;
                emulator.grant_delivery(&role_name).await;
                arn
            }
            Held::TrustingAnother => emulator.create_role(&role_name, OTHER_PRINCIPAL).await,
            // An ARN of the form IAM mints, under a name IAM holds nothing for.
            Held::Nothing => format!(
                "arn:aws:iam::{}:role/{role_name}",
                ::emulator_server::emulator_account_id()
            ),
        };
        if *bucket_exists {
            emulator.create_bucket(&bucket).await;
        }
        emulator
            .ok(
                "PutConfigurationRecorder",
                &json!({
                    "ConfigurationRecorder": {
                        "name": "the-recorder",
                        "roleARN": role,
                        "recordingGroup": { "allSupported": true },
                    }
                }),
            )
            .await;

        let (status, body) = emulator
            .call(
                "PutDeliveryChannel",
                &json!({
                    "DeliveryChannel": { "name": channel, "s3BucketName": bucket }
                }),
            )
            .await;

        match expected {
            Some(code) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, *code),
                    "case {case:?}: expected HTTP 400 {code}, got {status} with {body}"
                );
                let sentence = if *code == INSUFFICIENT_POLICY {
                    unable_to_assume(&bucket, &role)
                } else {
                    no_such_bucket(&bucket)
                };
                assert_eq!(
                    error_message(&body),
                    sentence,
                    "case {case:?}: expected {sentence:?}, got {:?}",
                    error_message(&body)
                );
                // A refused put persists nothing: the account holds no channel under the
                // name it named.
                let (read_status, read) = emulator
                    .call(
                        "DescribeDeliveryChannels",
                        &json!({ "DeliveryChannelNames": [channel] }),
                    )
                    .await;
                assert_eq!(
                    (read_status, error_code(&read).as_str()),
                    (400, "NoSuchDeliveryChannelException"),
                    "case {case:?}: a refused put must leave no channel behind, got \
                     {read_status} with {read}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the put to be taken, got {status} with {body}"
                );
                let read = emulator
                    .ok(
                        "DescribeDeliveryChannels",
                        &json!({ "DeliveryChannelNames": [channel] }),
                    )
                    .await;
                assert_eq!(
                    read["DeliveryChannels"][0]["s3BucketName"].as_str(),
                    Some(bucket.as_str()),
                    "case {case:?}: the taken channel must read back, got {read}"
                );
            }
        }
    }
}
