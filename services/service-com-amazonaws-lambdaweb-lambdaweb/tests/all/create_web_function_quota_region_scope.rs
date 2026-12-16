// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH stored web functions count against the quota
//! `CreateWebFunction` refuses at.
//!
//! RULE: a web function quota is the account's in ONE Region — "The quotas that apply to
//! web functions in your account in the current AWS Region" (source:
//! `smithy_query(query="shape", shape="AccountQuotas")`), and the usage held against it is
//! counted the same way ("The number of web functions in your account in the current AWS
//! Region", `AccountUsage$functionCount`) — so a create is refused as a quota only when the
//! Region it is signed for already holds the quota's worth of web functions, and the
//! functions of every other Region count against that Region alone.
//!
//! Every assertion goes over the wire through the same [`Emulator`] harness the
//! `web_function_lifecycle` suite uses: a request is built, dispatched through the
//! production router, and only the HTTP status, the `x-amzn-errortype` header and the JSON
//! body are inspected — so the count the refusal is decided from has to be the one the
//! account's own reader reports.
//!
//! The sibling suites `single_resource_region_scope` and `list_web_functions_region_scope`
//! pin the same partition for the operations that address ONE function and for the ones
//! that report on the account's functions as a set; this one pins it for the bound the
//! create path holds the account to, which is the other decision taken over the whole
//! stored set.
//!
//! The Region a call acts in is the caller's own (it is read off the request's credential
//! scope), so the per-Region quota is not the only bound: the store keeps a ceiling over
//! every Region together, and the second test pins that a create meeting it is refused as
//! that ceiling, naming it rather than the Region's quota.
//!
//! The rows differ along which Region signs the create (three Region forms, one of them in
//! another partition), whether the name it asks for is one the full Region already holds,
//! and — for the Region that IS full — whether the create comes before or after a delete
//! made room for it.

use serde_json::{json, Value};

use service_com_amazonaws_lambdaweb_lambdaweb::state::{
    MAX_FUNCTION_REGIONS, MAX_STORED_WEB_FUNCTIONS, MAX_WEB_FUNCTIONS,
};

use super::web_function_lifecycle::{Emulator, Reply};

/// The Region whose share of the store the test fills to the quota.
const FULL: &str = "us-east-1";

/// The Regions that hold nothing of their own to begin with. The rule generalises over
/// which Region signs the create, so the rows differ along the Region's form: the usual
/// two-word label, a three-word one, and a three-word label of another partition.
const ELSEWHERE: [&str; 3] = ["eu-west-1", "ap-southeast-2", "us-gov-west-1"];

/// The name of the web function at `index` of the run that fills a Region.
fn fill_name(index: usize) -> String {
    format!("fill-{index:04}")
}

/// `PUT /web-functions` signed for `region`, asking for the bare function and nothing
/// under it: the quota the test is about counts functions, so no row needs a revision or
/// an endpoint.
async fn create(emulator: &Emulator, region: &str, name: &str) -> Reply {
    emulator
        .send(
            "PUT",
            "/web-functions",
            region,
            Some(json!({ "functionName": name })),
        )
        .await
}

/// Create the web function `name` in `region`, which must be admitted.
async fn create_accepted(emulator: &Emulator, region: &str, name: &str, case: &str) {
    let reply = create(emulator, region, name).await;
    assert_eq!(
        reply.status, 202,
        "case {case}: CreateWebFunction {name:?} in {region} expected 202, got {} with {:?}",
        reply.status, reply.body
    );
}

/// `accountUsage.functionCount` as `GetWebAccountSettings` reports it for `region` — the
/// account's own count of the web functions that Region holds.
async fn function_count(emulator: &Emulator, region: &str, case: &str) -> i64 {
    let reply = emulator
        .send("GET", "/web-account-settings", region, None)
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case}: GetWebAccountSettings in {region} expected 200, got {} with {:?}",
        reply.status, reply.body
    );
    reply
        .field("accountUsage")
        .and_then(|usage| usage.get("functionCount"))
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!(
                "case {case}: accountUsage.functionCount is required, got {:?}",
                reply.body
            )
        })
}

/// The quota's worth of web functions, as an `accountUsage.functionCount` to compare
/// against.
fn quota_as_count() -> i64 {
    i64::try_from(MAX_WEB_FUNCTIONS).expect("the quota fits the reported count")
}

/// Assert `reply` is the modelled quota refusal: `ServiceQuotaExceededException`, which the
/// model gives `@httpError(402)`, carrying `expected_message` — the sentence that names the
/// bound the request would have passed.
fn assert_refused_as_a_quota(case: &str, reply: &Reply, expected_message: &str) {
    assert_eq!(
        reply.status, 402,
        "case {case}: expected HTTP 402, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error(),
        "ServiceQuotaExceededException",
        "case {case}: expected ServiceQuotaExceededException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("message").as_deref(),
        Some(expected_message),
        "case {case}: expected the message {expected_message:?}, got {:?}",
        reply.body
    );
}

/// The sentence a create is refused with when the Region it acts in already holds the
/// web functions the account may have there.
fn region_quota_message() -> String {
    format!(
        "The request would exceed the maximum number of web functions ({MAX_WEB_FUNCTIONS}) \
         for this account"
    )
}

/// The sentence a create is refused with when the stored set has reached the ceiling this
/// emulator keeps over every Region together.
fn store_ceiling_message() -> String {
    format!(
        "The request would exceed the maximum number of web functions \
         ({MAX_STORED_WEB_FUNCTIONS}) stored for this account across all Regions"
    )
}

/// Region labels for the test of the store-wide ceiling: one more than the Regions' worth
/// of the per-Region quota the store keeps, so the last of them meets a store that is at
/// the ceiling while its own Region holds nothing. Real Region labels, in the three forms
/// the model's `Region` member admits.
const FILLABLE_REGIONS: [&str; 11] = [
    "us-east-1",
    "us-east-2",
    "us-west-1",
    "us-west-2",
    "eu-west-1",
    "eu-central-1",
    "ap-south-1",
    "ap-southeast-1",
    "ap-southeast-2",
    "sa-east-1",
    "ca-central-1",
];

#[tokio::test]
async fn the_store_is_bounded_over_every_region_a_caller_signs_for() {
    // RULE: the Region a call acts in is the caller's to choose (it is read off the
    // request's own credential scope), so the stored set is bounded over every Region
    // together as well as within one: once it holds the ceiling, a create is refused as a
    // quota whichever Region signs it — naming the bound it would have passed, which is
    // the store-wide one and not the Region's.
    assert!(
        FILLABLE_REGIONS.len() > MAX_FUNCTION_REGIONS,
        "case the table itself: the rows must reach past the Regions' worth the store keeps \
         ({MAX_FUNCTION_REGIONS}), got {} Regions",
        FILLABLE_REGIONS.len()
    );
    let emulator = Emulator::new();

    // Every Region but the last filled to its own quota: that is the ceiling, reached
    // without any one Region passing the quota it may hold.
    for region in FILLABLE_REGIONS.iter().take(MAX_FUNCTION_REGIONS) {
        for index in 0..MAX_WEB_FUNCTIONS {
            create_accepted(&emulator, region, &fill_name(index), "filling the store").await;
        }
    }

    // The Region past them holds nothing at all, so its own quota is free — and the create
    // is still refused, on the store-wide ceiling.
    let last = FILLABLE_REGIONS[MAX_FUNCTION_REGIONS];
    let case = format!("a create in {last} once the store is at its ceiling");
    assert_eq!(
        function_count(&emulator, last, &case).await,
        0,
        "case {case}: expected a Region that holds nothing of its own"
    );
    let refused = create(&emulator, last, "past-the-ceiling").await;
    assert_refused_as_a_quota(&case, &refused, &store_ceiling_message());
    assert_eq!(
        function_count(&emulator, last, &case).await,
        0,
        "case {case}: the refused create stores nothing"
    );

    // Room made anywhere in the store is room the next create may take, in that Region or
    // in another: the ceiling is on what the store HOLDS.
    let deleted = emulator
        .send(
            "DELETE",
            &format!("/web-functions/{}", fill_name(0)),
            FILLABLE_REGIONS[0],
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 204,
        "case room made by a delete: DeleteWebFunction expected 204, got {} with {:?}",
        deleted.status, deleted.body
    );
    create_accepted(&emulator, last, "past-the-ceiling", "room made by a delete").await;
    let refused = create(&emulator, last, "one-more").await;
    assert_refused_as_a_quota(
        "the ceiling again after the room was taken",
        &refused,
        &store_ceiling_message(),
    );
}

#[tokio::test]
async fn the_web_function_quota_is_counted_in_the_region_the_create_acts_in() {
    let emulator = Emulator::new();

    // One Region filled to exactly the quota it may hold.
    for index in 0..MAX_WEB_FUNCTIONS {
        create_accepted(&emulator, FULL, &fill_name(index), "filling the Region").await;
    }
    assert_eq!(
        function_count(&emulator, FULL, "the filled Region").await,
        quota_as_count(),
        "case the filled Region: expected the quota's worth of functions in {FULL}"
    );

    // That Region is full, so its own next create is refused as the quota it is — and
    // refuses nothing of the store: the function it asked for is not there afterwards and
    // the Region's count has not moved.
    let refused = create(&emulator, FULL, "one-too-many").await;
    assert_refused_as_a_quota(
        "one past the quota in the full Region",
        &refused,
        &region_quota_message(),
    );
    let read = emulator
        .send("GET", "/web-functions/one-too-many", FULL, None)
        .await;
    assert_eq!(
        read.status, 404,
        "case one past the quota in the full Region: the refused create stores nothing, \
         got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        function_count(&emulator, FULL, "after the quota refusal").await,
        quota_as_count(),
        "case after the quota refusal: the refused create must not move the Region's usage"
    );

    // Every other Region holds nothing of its own, so the functions of the full Region
    // count against it alone: a create there is admitted — under a name of its own, and
    // under a name the full Region already holds.
    for (position, region) in ELSEWHERE.iter().enumerate() {
        let case = format!("a create in the empty Region {region}");
        assert_eq!(
            function_count(&emulator, region, &case).await,
            0,
            "case {case}: expected a Region that holds nothing of its own"
        );
        create_accepted(&emulator, region, &format!("own-{position}"), &case).await;
        create_accepted(&emulator, region, &fill_name(0), &case).await;
        assert_eq!(
            function_count(&emulator, region, &case).await,
            2,
            "case {case}: expected this Region's own two functions"
        );
        assert_eq!(
            function_count(&emulator, FULL, &case).await,
            quota_as_count(),
            "case {case}: a create in {region} must not move {FULL}'s usage"
        );
    }

    // The bound is on what the Region HOLDS, not on the creates it has ever served: a
    // delete there makes room for exactly one more.
    let deleted = emulator
        .send(
            "DELETE",
            &format!("/web-functions/{}", fill_name(0)),
            FULL,
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 204,
        "case room made by a delete: DeleteWebFunction expected 204, got {} with {:?}",
        deleted.status, deleted.body
    );
    create_accepted(&emulator, FULL, "one-too-many", "room made by a delete").await;
    assert_eq!(
        function_count(&emulator, FULL, "room made by a delete").await,
        quota_as_count(),
        "case room made by a delete: expected the Region back at the quota"
    );

    // ...and the one past it is refused again, in the Region that is full and nowhere else.
    let refused = create(&emulator, FULL, "one-more").await;
    assert_refused_as_a_quota("one past the quota again", &refused, &region_quota_message());
    for region in ELSEWHERE {
        create_accepted(
            &emulator,
            region,
            "one-more",
            "the refusal is the full Region's alone",
        )
        .await;
    }
}
