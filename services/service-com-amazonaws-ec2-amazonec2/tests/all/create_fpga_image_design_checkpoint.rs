// SPDX-License-Identifier: CC0-1.0

//! The DESIGN CHECKPOINT a `CreateFpgaImage` is built from, where Amazon S3 owns it.
//!
//! "Creates an Amazon FPGA Image (AFI) from the specified design checkpoint (DCP)"
//! (`CreateFpgaImage`), and the checkpoint is "the location of the encrypted design checkpoint
//! in Amazon S3" (`$InputStorageLocation`), so the rules under test are
//!
//! 1. A LOCATION THE OBJECT STORE SERVES IS A DESIGN CHECKPOINT: an object a caller staged with
//!    `PutObject` is read where Amazon S3 holds it, the call answers HTTP 200 with the AFI's own
//!    identifiers, and `DescribeFpgaImages` reports that AFI — `pending` at first, since "the
//!    create operation is asynchronous", then `available`, the state of an AFI built from the
//!    checkpoint the call read.
//! 2. A LOCATION IT DOES NOT SERVE IS ONE THE SERVICE CANNOT ACCESS: a bucket Amazon S3 holds
//!    no bucket under, and a key it holds no object at, are refused with 400
//!    `InaccessibleStorageLocation` naming the bucket and key the request sent, and NOTHING is
//!    minted.
//! 3. ONE `ClientToken` NAMES ONE AFI: a replay of the same request reports the AFI it already
//!    minted and reads no checkpoint for it.
//!
//! Both services are mounted on ONE shared engine, exactly as the assembled emulator mounts
//! them, so the checkpoint is staged through Amazon S3's own wire and the read the create makes
//! is served out of the state Amazon S3 serves its own reads from. That is why this suite lives
//! beside [`super::create_fpga_image`], which pins the half of the contract that needs no object
//! store: every fact of the request that is answered ahead of the read.
//!
//! The rows differ along what the rules generalise over: the form of the key the checkpoint is
//! staged at, how large the object is, which part of the location does not resolve, and which
//! optional members the request carries.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use ec2::state::{
    FPGA_IMAGE_GLOBAL_ID_PREFIX, FPGA_IMAGE_ID_PREFIX, FPGA_IMAGE_STATE_AVAILABLE,
    FPGA_IMAGE_STATE_PENDING, TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, unescaped};
use super::wire::{Param, child, child_text, document, param};

/// The Region every call here is signed for, and the Region an Amazon S3 `CreateBucket` with no
/// `CreateBucketConfiguration` places a bucket in.
const REGION: &str = "us-east-1";

/// The bucket the design checkpoints of this suite are staged in.
const BUCKET: &str = "my-design-checkpoints";

/// A bucket name inside every one of Amazon S3's naming rules that no `CreateBucket` here makes.
const ABSENT_BUCKET: &str = "my-design-checkpoints-missing";

/// The code EC2 answers when it cannot read the Amazon S3 location a request named.
const INACCESSIBLE: &str = "InaccessibleStorageLocation";

/// The deadline a poll gives up at: a large multiple of the service's own transition span, so an
/// assertion is about the state the clock owes and never about how fast the host runs.
fn settle_deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// EC2 and Amazon S3 over ONE shared engine, exactly as the assembled router mounts them: the
/// bucket a design checkpoint is staged in, and the object in it, are that service's resources.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere.
        router.set_request_authentication(false);
        router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router }
    }

    /// The SigV4 `Authorization` whose credential scope names `service`, which is what routes the
    /// request. The signature is never checked.
    fn authorization(service: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{REGION}/{service}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=00"
        )
    }

    /// One Amazon S3 REST call, path style: the status and the body.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, String) {
        let request = http::Request::builder()
            .method(method)
            .uri(path.to_string())
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", Self::authorization("s3"))
            .body(Bytes::copy_from_slice(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(response.body()).to_string();
        (status, body)
    }

    /// Create a bucket through Amazon S3's own wire.
    async fn given_bucket(&self, case: &str, name: &str) {
        let (status, body) = self.s3("PUT", &format!("/{name}"), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateBucket({name}) must succeed, got {status} with {body}"
        );
    }

    /// Stage one object through Amazon S3's own wire, and assert the store took it.
    async fn given_object(&self, case: &str, bucket: &str, key: &str, bytes: &[u8]) {
        let (status, body) = self.s3("PUT", &format!("/{bucket}/{key}"), bytes).await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutObject({bucket}/{key}) must succeed, got {status} with {body}"
        );
    }

    /// One of EC2's own ec2Query actions.
    async fn ec2_call(&self, action: &str, params: &[Param]) -> (u16, String) {
        super::ec2_query::call(&self.router, REGION, action, params).await
    }

    /// One of EC2's own actions, requiring a 200, and the body it answered.
    async fn ec2_ok(&self, case: &str, action: &str, params: &[Param]) -> String {
        let (status, body) = self.ec2_call(action, params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
        );
        body
    }

    /// Every AFI OF THIS ACCOUNT that `DescribeFpgaImages` reports, as this suite reads one.
    ///
    /// The AFIs published to every account under an owner alias
    /// (`state::published_fpga_image_specs`) are part of a fresh account's store and carry
    /// that alias; an AFI this account minted carries none, so the alias is what separates
    /// what a create of this suite produced from what was already there.
    async fn described(&self, case: &str) -> Vec<ReportedImage> {
        let body = self.ec2_ok(case, "DescribeFpgaImages", &[]).await;
        let parsed = document(case, &body);
        parsed
            .descendants()
            .filter(|node| node.is_element() && child_text(*node, "fpgaImageId").is_some())
            .filter(|node| child_text(*node, "ownerAlias").is_none())
            .map(|node| ReportedImage {
                id: child_text(node, "fpgaImageId").unwrap_or_default(),
                global_id: child_text(node, "fpgaImageGlobalId").unwrap_or_default(),
                name: child_text(node, "name"),
                description: child_text(node, "description"),
                public: child_text(node, "public"),
                state: child(node, "state")
                    .and_then(|state| child_text(state, "code"))
                    .unwrap_or_default(),
                state_message: child(node, "state").and_then(|state| child_text(state, "message")),
            })
            .collect()
    }

    /// The AFI `fpga_image_id` names, looked at AGAIN until its state is not `pending` — the
    /// CONDITION the clock owes, never a span of wall clock, so a loaded host costs more looks
    /// rather than a different answer.
    async fn settled(&self, case: &str, fpga_image_id: &str) -> ReportedImage {
        let deadline = Instant::now() + settle_deadline();
        loop {
            let reported = self.described(case).await;
            let found = reported
                .iter()
                .find(|image| image.id == fpga_image_id)
                .cloned();
            if let Some(image) = found {
                if image.state != FPGA_IMAGE_STATE_PENDING {
                    return image;
                }
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the AFI {fpga_image_id} never left {FPGA_IMAGE_STATE_PENDING}; \
                 last seen {reported:?}"
            );
            tokio::time::sleep(TRANSITION_DELAY / 10).await;
        }
    }
}

/// One AFI as `DescribeFpgaImages` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedImage {
    /// The `fpgaImageId` the service minted.
    id: String,
    /// The `fpgaImageGlobalId` it minted beside it.
    global_id: String,
    /// The name the request gave the AFI, where it gave one.
    name: Option<String>,
    /// The description the request gave it, where it gave one.
    description: Option<String>,
    /// Whether the AFI is public, as text.
    public: Option<String>,
    /// The `FpgaImageStateCode` the AFI is in.
    state: String,
    /// The message beside that state, for a creation that settled as a failure.
    state_message: Option<String>,
}

/// The parameters of a `CreateFpgaImage` whose design checkpoint is at `bucket`/`key`.
fn create_params(bucket: &str, key: &str) -> Vec<Param> {
    vec![
        param("InputStorageLocation.Bucket", bucket),
        param("InputStorageLocation.Key", key),
    ]
}

/// The message EC2 answers `InaccessibleStorageLocation` with: its fixed text, with the bucket
/// and the key taken from the request that could not be served.
fn inaccessible_message(bucket: &str, key: &str) -> String {
    format!(
        "Error accessing resource in S3. Check permissions, naming, and ensure the bucket \
         is within the same region as the API endpoint. Bucket: {bucket}, Key: {key}."
    )
}

/// Whether `id` carries `prefix` and a run of lowercase hexadecimal digits, which is the form
/// every identifier this service mints takes.
fn is_minted_id(prefix: &str, id: &str) -> bool {
    id.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|digits| {
            !digits.is_empty()
                && digits
                    .chars()
                    .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase())
        })
}

/// RULE 1: a checkpoint the object store SERVES is one the create is built from, and the AFI it
/// mints reads back through `DescribeFpgaImages`.
///
/// The rows differ along the FORM of the key the object is staged at and how large that object
/// is — a design checkpoint is the object at an address, whatever shape the address takes.
#[tokio::test]
async fn a_staged_design_checkpoint_mints_an_afi_that_reads_back() {
    let emulator = Emulator::new();
    let setup = "the bucket the checkpoints are staged in";
    emulator.given_bucket(setup, BUCKET).await;

    // (case, the key the checkpoint is staged at, the bytes staged there)
    let rows: Vec<(&str, &str, &[u8])> = vec![
        ("a key at the root of the bucket", "checkpoint.tar", b"dcp"),
        (
            "a key several prefixes deep",
            "teams/fpga/dcp/2024/checkpoint.tar",
            b"a larger design checkpoint tarball",
        ),
        ("a key of one character", "a", b"d"),
        ("a key with dots and hyphens", "dcp.v2-final.tar", b"dcp"),
        ("an object of no bytes at all", "empty.tar", b""),
    ];

    for (case, key, bytes) in rows {
        emulator.given_object(case, BUCKET, key, bytes).await;

        let mut params = create_params(BUCKET, key);
        params.push(param("Name", &format!("afi-for-{key}")));
        params.push(param("Description", "built from a staged checkpoint"));
        let body = emulator.ec2_ok(case, "CreateFpgaImage", &params).await;

        let fpga_image_id = element(&body, "fpgaImageId")
            .unwrap_or_else(|| panic!("case {case:?}: no <fpgaImageId> in {body}"));
        let global_id = element(&body, "fpgaImageGlobalId")
            .unwrap_or_else(|| panic!("case {case:?}: no <fpgaImageGlobalId> in {body}"));
        assert!(
            is_minted_id(FPGA_IMAGE_ID_PREFIX, &fpga_image_id)
                && is_minted_id(FPGA_IMAGE_GLOBAL_ID_PREFIX, &global_id),
            "case {case:?}: expected the minted identifier forms, got {fpga_image_id:?} and \
             {global_id:?}"
        );

        // Read straight back: "the create operation is asynchronous", so the AFI is reported in
        // the transient state its creation starts in.
        let reported = emulator.described(case).await;
        let fresh = reported
            .iter()
            .find(|image| image.id == fpga_image_id)
            .unwrap_or_else(|| panic!("case {case:?}: {fpga_image_id} is not reported: {reported:?}"));
        assert_eq!(
            (
                fresh.global_id.as_str(),
                fresh.name.as_deref(),
                fresh.description.as_deref(),
                fresh.public.as_deref(),
                fresh.state.as_str(),
            ),
            (
                global_id.as_str(),
                Some(format!("afi-for-{key}").as_str()),
                Some("built from a staged checkpoint"),
                Some("false"),
                FPGA_IMAGE_STATE_PENDING,
            ),
            "case {case:?}: expected the AFI the create minted, got {fresh:?}"
        );

        // The clock owes the outcome, which a creation whose checkpoint was READ reaches as the
        // state of an AFI that holds a bitstream — with nothing to say about it.
        let settled = emulator.settled(case, &fpga_image_id).await;
        assert_eq!(
            (settled.state.as_str(), settled.state_message.as_deref()),
            (FPGA_IMAGE_STATE_AVAILABLE, None),
            "case {case:?}: expected the creation to settle as a success, got {settled:?}"
        );
    }
}

/// RULE 2: a location the object store does not serve is one the service cannot access, and
/// nothing is minted for it.
///
/// The rows differ along WHICH part of the location does not resolve — the bucket, the key, the
/// exact spelling of the key — so no row is the specification.
#[tokio::test]
async fn a_location_the_object_store_does_not_serve_is_refused() {
    let emulator = Emulator::new();
    let setup = "the bucket one checkpoint is staged in";
    emulator.given_bucket(setup, BUCKET).await;
    emulator
        .given_object(setup, BUCKET, "dcp/checkpoint.tar", b"dcp")
        .await;

    // (case, the bucket, the key)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a bucket Amazon S3 holds no bucket under",
            ABSENT_BUCKET,
            "dcp/checkpoint.tar",
        ),
        (
            "a key the bucket holds no object at",
            BUCKET,
            "dcp/other.tar",
        ),
        (
            "the prefix of a key the bucket does hold",
            BUCKET,
            "dcp/checkpoint",
        ),
        (
            "a key that differs only in case",
            BUCKET,
            "DCP/Checkpoint.tar",
        ),
        (
            "a bucket name outside Amazon S3's naming rules",
            "Design_Checkpoints",
            "dcp/checkpoint.tar",
        ),
    ];

    for (case, bucket, key) in rows {
        let (status, body) = emulator
            .ec2_call("CreateFpgaImage", &create_params(bucket, key))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INACCESSIBLE,
            "case {case:?}: expected {INACCESSIBLE}, got {body}"
        );
        let message = unescaped(&element(&body, "Message").unwrap_or_default());
        assert_eq!(
            message,
            inaccessible_message(bucket, key),
            "case {case:?}: expected the refusal to name the location it could not read, got \
             {message:?}"
        );
    }

    // Not one of them minted an AFI: the account holds none of its own at all.
    let reported = emulator.described("after the refusals").await;
    assert!(
        reported.is_empty(),
        "a refused create mints no AFI, got {reported:?}"
    );
}

/// RULE 3: one `ClientToken` names one AFI — a replay reports the AFI it already minted, and the
/// account still holds exactly one.
#[tokio::test]
async fn a_replayed_client_token_reports_the_afi_it_already_minted() {
    let emulator = Emulator::new();
    let case = "the same request sent twice under one client token";
    emulator.given_bucket(case, BUCKET).await;
    emulator
        .given_object(case, BUCKET, "dcp/checkpoint.tar", b"dcp")
        .await;

    let mut params = create_params(BUCKET, "dcp/checkpoint.tar");
    params.push(param("ClientToken", "one-token"));

    let first = emulator.ec2_ok(case, "CreateFpgaImage", &params).await;
    let second = emulator.ec2_ok(case, "CreateFpgaImage", &params).await;
    assert_eq!(
        (
            element(&first, "fpgaImageId"),
            element(&first, "fpgaImageGlobalId")
        ),
        (
            element(&second, "fpgaImageId"),
            element(&second, "fpgaImageGlobalId")
        ),
        "case {case:?}: expected the replay to report the AFI the first call minted, got \
         {first} then {second}"
    );

    let reported = emulator.described(case).await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected one AFI to have been minted, got {reported:?}"
    );
}
