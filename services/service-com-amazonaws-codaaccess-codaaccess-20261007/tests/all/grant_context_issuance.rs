// SPDX-License-Identifier: CC0-1.0

//! `IssueGrantContext` over the wire: what it issues, from what, and what it refuses.
//!
//! Every call here goes through the router's `dispatch`, so a request is deserialized,
//! constraint-checked, handled and serialized exactly as a client's would be — which is the
//! only way a suite can see the modelled error code and HTTP status the operation answers
//! with.
//!
//! The rule under test is the operation's own documentation: a grant context is issued from
//! the capability grant the request names, which has to resolve for the caller — the access
//! group's resource policy must allow them, the grant must be associated with that group,
//! `ACTIVE`, of type `DELEGATION_AND_ACCESS`, with an `ACCEPTED` delegation that still has
//! time left — and its session "lasts up to 1 hour and ends no later than the delegation's
//! `ExpiresAt`".

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_codaaccess_codaaccess_20261007::state::{
    access_group_arn, capability_grant_arn, ComAmazonawsCodaaccessCodaaccess20261007State,
    DELEGATION_STATUS_ACCEPTED, GRANT_STATUS_ACTIVE, GRANT_TYPE_DELEGATION_AND_ACCESS,
    MAX_SESSION_DURATION, PROVISIONED_ACCESS_GROUP_NAME, PROVISIONED_CAPABILITY_GRANT_NAME,
    REQUIRED_SESSION_CONTEXT_KEYS,
};
use service_com_amazonaws_codaaccess_codaaccess_20261007::EmulatedService;

/// This service's sigv4 signing name and endpoint prefix (`OPERATIONS.md`, "Wire protocol").
const SIGNING_NAME: &str = "coda-access";
/// The region the test requests are signed for.
const REGION: &str = "us-east-1";
/// The `X-Amz-Target` prefix this `awsJson1_0` service routes on (`OPERATIONS.md`).
const TARGET: &str = "CODAAccess_20261007.IssueGrantContext";

/// What `AccessDeniedException` says, as this service's model words that error — written
/// here rather than read back out of the handler the suite is testing.
const ACCESS_DENIED_MESSAGE: &str = "You don't have permission to perform this action.";
/// What `ValidationException` says, as this service's model words that error.
const VALIDATION_MESSAGE: &str = "The request was rejected because the input is not valid.";

/// An account that is not this emulator's, in the twelve-digit form both input ARN patterns
/// admit (`^arn:aws[a-z0-9-]*:coda::[0-9]{12}:…`).
const OTHER_ACCOUNT: &str = "123456789012";

/// One emulator: the router that dispatches, and the shared engine its service was built
/// from, so a suite can seed or read the store the handler uses.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite signs nothing; authentication is the framework's concern, not this
        // service's.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// This service's store, as the handler reaches it.
    fn state(&self) -> ::engine::ServiceState<ComAmazonawsCodaaccessCodaaccess20261007State> {
        self.engine
            .state::<ComAmazonawsCodaaccessCodaaccess20261007State>()
    }

    /// Dispatch one `IssueGrantContext` call and answer its HTTP status and JSON body.
    async fn issue(&self, group_arn: &str, grant_arn: &str) -> Reply {
        let body = json!({
            "AccessGroupArn": group_arn,
            "CapabilityGrantArn": grant_arn,
        });
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{SIGNING_NAME}.{REGION}.amazonaws.com/"))
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", TARGET)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTEXAMPLE/20260101/{REGION}/{SIGNING_NAME}\
                     /aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }
}

/// What a call answered.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// The wire error code: the local name of the shape `__type` names, which is what a
    /// client branches on.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// The error message the body carries, under either casing the JSON error envelopes use.
    fn error_message(&self) -> String {
        for member in ["message", "Message"] {
            if let Some(text) = self.body.get(member).and_then(Value::as_str) {
                return text.to_string();
            }
        }
        String::new()
    }

    /// One member of the issued `GrantContext`, as text.
    fn grant_context(&self, member: &str) -> String {
        self.body
            .get("GrantContext")
            .and_then(|context| context.get(member))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// `GrantContext.ProvidedContext`'s `member`, as text.
    fn provided_context(&self, member: &str) -> String {
        self.body
            .get("GrantContext")
            .and_then(|context| context.get("ProvidedContext"))
            .and_then(|provided| provided.get(member))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// `GrantContext.ExpiresAt` in seconds since the epoch, which is how `awsJson1_0`
    /// carries a timestamp.
    fn expires_at(&self) -> f64 {
        self.body
            .get("GrantContext")
            .and_then(|context| context.get("ExpiresAt"))
            .and_then(Value::as_f64)
            .unwrap_or_default()
    }
}

/// The ARNs of the access group and capability grant a fresh store holds provisioned.
fn provisioned() -> (String, String) {
    (
        access_group_arn(PROVISIONED_ACCESS_GROUP_NAME),
        capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME),
    )
}

/// `at` truncated to a whole second, so an expiry a case seeds survives the wire's
/// epoch-seconds rendering without a fractional part to reason about.
fn whole_second(at: SystemTime) -> SystemTime {
    let since_epoch = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH + Duration::from_secs(since_epoch.as_secs())
}

/// `at` in seconds since the epoch.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// A tolerance for comparing a rendered epoch-seconds timestamp against the instant it was
/// built from: a millisecond, which is about how the number renders and nothing else — both
/// sides of every comparison below are whole seconds.
const RENDERING_TOLERANCE: f64 = 1.0e-3;

/// Every member of an issued grant context is read back out of the grant's own record, and
/// the context is recorded under the request id it answered.
#[tokio::test]
async fn an_issued_grant_context_is_built_from_the_grant_it_names() {
    let harness = Harness::new();
    let (group, grant) = provisioned();
    let reply = harness.issue(&group, &grant).await;
    assert_eq!(
        reply.status, 200,
        "case the provisioned grant: expected HTTP 200, got {reply:?}"
    );

    let (role_arn, provider_arn, context_assertion) = {
        let state = harness.state();
        let state = state.lock();
        let record = state
            .grants
            .get(&grant)
            .expect("the store holds the provisioned grant");
        (
            record.role_arn.clone(),
            record.provider_arn.clone(),
            record.context_assertion.clone(),
        )
    };
    for (member, expected, actual) in [
        ("RoleArn", role_arn, reply.grant_context("RoleArn")),
        (
            "ProvidedContext.ProviderArn",
            provider_arn,
            reply.provided_context("ProviderArn"),
        ),
        (
            "ProvidedContext.ContextAssertion",
            context_assertion,
            reply.provided_context("ContextAssertion"),
        ),
    ] {
        assert_eq!(
            actual, expected,
            "case {member}: expected the grant record's own value {expected:?}, got {actual:?}"
        );
    }

    let request_id = reply.grant_context("RequestId");
    assert!(
        (1..=64).contains(&request_id.len())
            && request_id.chars().all(|character| {
                character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
            }),
        "case RequestId: expected the modelled ^[a-z0-9-]{{1,64}}$ form, got {request_id:?}"
    );

    let state = harness.state();
    let state = state.lock();
    let issued = state
        .issued
        .get(&request_id)
        .unwrap_or_else(|| panic!("case RequestId {request_id:?}: expected a recorded context"));
    assert_eq!(
        issued.capability_grant_arn, grant,
        "case the recorded context's grant: expected {grant:?}, got {:?}",
        issued.capability_grant_arn
    );
    assert_eq!(
        issued.access_group_arn, group,
        "case the recorded context's access group: expected {group:?}, got {:?}",
        issued.access_group_arn
    );
    assert!(
        (epoch_seconds(issued.expires_at) - reply.expires_at()).abs() < RENDERING_TOLERANCE,
        "case the recorded context's expiry: expected the answered ExpiresAt {}, got {}",
        reply.expires_at(),
        epoch_seconds(issued.expires_at)
    );
}

/// `ExpiresAt` is `min(now + 1h, delegation.ExpiresAt)`: the session cap binds when the
/// delegation outlives it, and the delegation binds when it does not.
#[tokio::test]
async fn expires_at_is_the_earlier_of_the_session_cap_and_the_delegation() {
    // Spans of delegation left when the call arrives: well inside the cap, just inside it,
    // exactly at it, and past it. The cap itself is the operation's documented hour.
    let cap = MAX_SESSION_DURATION;
    for (case, remaining) in [
        ("a minute of delegation left", Duration::from_secs(60)),
        ("half the cap left", cap / 2),
        ("a second less than the cap", cap - Duration::from_secs(1)),
        ("exactly the cap", cap),
        ("twice the cap", cap * 2),
        ("half a day", Duration::from_secs(12 * 60 * 60)),
    ] {
        let harness = Harness::new();
        let group = access_group_arn("spanned");
        let grant = capability_grant_arn("spanned");
        let before = whole_second(SystemTime::now());
        let delegation_expires_at = before + remaining;
        {
            let state = harness.state();
            let mut state = state.lock();
            let principal = ::service_common::caller_principal::ambient_user_arn();
            state.provision(&group, &grant, &principal, delegation_expires_at);
        }
        let reply = harness.issue(&group, &grant).await;
        let after = SystemTime::now();
        assert_eq!(
            reply.status, 200,
            "case {case}: expected HTTP 200, got {reply:?}"
        );
        if remaining <= cap {
            // The delegation ends at or before the earliest the cap could, so it binds and
            // the answer is exactly the delegation's own expiry.
            let expected = epoch_seconds(delegation_expires_at);
            assert!(
                (reply.expires_at() - expected).abs() < RENDERING_TOLERANCE,
                "case {case}: expected ExpiresAt to be the delegation's {expected}, got {}",
                reply.expires_at()
            );
        } else {
            // The cap binds: the answer is one hour past whenever the call was served, which
            // is somewhere in the window the call was made in.
            let earliest = epoch_seconds(before + cap);
            let latest = epoch_seconds(after + cap);
            assert!(
                reply.expires_at() >= earliest - RENDERING_TOLERANCE
                    && reply.expires_at() <= latest + RENDERING_TOLERANCE,
                "case {case}: expected ExpiresAt within [{earliest}, {latest}], got {}",
                reply.expires_at()
            );
            assert!(
                reply.expires_at() < epoch_seconds(delegation_expires_at),
                "case {case}: expected ExpiresAt before the delegation's {}, got {}",
                epoch_seconds(delegation_expires_at),
                reply.expires_at()
            );
        }
    }
}

/// "Each call returns a new grant context": two calls answer two request ids, and the store
/// holds both.
#[tokio::test]
async fn each_call_issues_a_new_grant_context() {
    let harness = Harness::new();
    let (group, grant) = provisioned();
    let mut ids = Vec::new();
    for call in 1..=3 {
        let reply = harness.issue(&group, &grant).await;
        assert_eq!(
            reply.status, 200,
            "case call {call}: expected HTTP 200, got {reply:?}"
        );
        ids.push(reply.grant_context("RequestId"));
    }
    let state = harness.state();
    let state = state.lock();
    for (index, id) in ids.iter().enumerate() {
        assert!(
            !ids[..index].contains(id),
            "case call {}: expected a request id no earlier call answered, got the repeat {id:?}",
            index + 1
        );
        assert!(
            state.issued.contains_key(id),
            "case call {}: expected {id:?} among the issued contexts, got {:?}",
            index + 1,
            state.issued.keys().collect::<Vec<_>>()
        );
    }
}

/// What a case seeds, and the pair of ARNs it then calls with.
type Setup = fn(&mut ComAmazonawsCodaaccessCodaaccess20261007State) -> (String, String);

/// A call whose access group or grant does not resolve for the caller answers
/// `AccessDeniedException`, whichever of the documented reasons it fails for — and issues
/// nothing.
#[tokio::test]
async fn a_grant_that_does_not_resolve_for_the_caller_is_denied() {
    let cases: [(&str, Setup); 12] = [
        ("an access group the account does not hold", |_state| {
            (access_group_arn("absent"), provisioned().1)
        }),
        ("a capability grant the account does not hold", |_state| {
            (provisioned().0, capability_grant_arn("absent"))
        }),
        (
            "a grant associated with another access group",
            |state| {
                let other_group = access_group_arn("other");
                let other_grant = capability_grant_arn("other");
                let principal = ::service_common::caller_principal::ambient_user_arn();
                let expires = SystemTime::now() + Duration::from_secs(3 * 60 * 60);
                state.provision(&other_group, &other_grant, &principal, expires);
                (provisioned().0, other_grant)
            },
        ),
        ("a grant whose status is PENDING", |state| {
            let (group, grant) = provisioned();
            if let Some(record) = state.grants.get_mut(&grant) {
                record.status = "PENDING".to_string();
            }
            (group, grant)
        }),
        ("a grant whose status is REVOKED", |state| {
            let (group, grant) = provisioned();
            if let Some(record) = state.grants.get_mut(&grant) {
                record.status = "REVOKED".to_string();
            }
            (group, grant)
        }),
        // `DELEGATION_ONLY` is the other member of CODA's `CapabilityType` enum
        // (`CreateCapability`: "one of: DELEGATION_AND_ACCESS | DELEGATION_ONLY").
        ("a grant of type DELEGATION_ONLY", |state| {
            let (group, grant) = provisioned();
            if let Some(record) = state.grants.get_mut(&grant) {
                record.grant_type = "DELEGATION_ONLY".to_string();
            }
            (group, grant)
        }),
        ("a delegation that is still REQUESTED", |state| {
            let (group, grant) = provisioned();
            if let Some(record) = state.grants.get_mut(&grant) {
                record.delegation_status = "REQUESTED".to_string();
            }
            (group, grant)
        }),
        ("a delegation that was REJECTED", |state| {
            let (group, grant) = provisioned();
            if let Some(record) = state.grants.get_mut(&grant) {
                record.delegation_status = "REJECTED".to_string();
            }
            (group, grant)
        }),
        ("a delegation that expired an hour ago", |state| {
            let (group, grant) = provisioned();
            if let Some(record) = state.grants.get_mut(&grant) {
                record.delegation_expires_at = SystemTime::now() - Duration::from_secs(60 * 60);
            }
            (group, grant)
        }),
        (
            "a caller the access group's resource policy does not allow",
            |state| {
                let (group, grant) = provisioned();
                if let Some(record) = state.access_groups.get_mut(&group) {
                    record.resource_policy_allows.clear();
                }
                (group, grant)
            },
        ),
        ("an access group in another account", |_state| {
            (
                format!("arn:aws:coda::{OTHER_ACCOUNT}:access-group/{PROVISIONED_ACCESS_GROUP_NAME}"),
                provisioned().1,
            )
        }),
        ("a capability grant in another account", |_state| {
            (
                provisioned().0,
                format!(
                    "arn:aws:coda::{OTHER_ACCOUNT}:capability-grant/{PROVISIONED_CAPABILITY_GRANT_NAME}"
                ),
            )
        }),
    ];

    for (case, setup) in cases {
        let harness = Harness::new();
        let (group, grant) = {
            let state = harness.state();
            let mut state = state.lock();
            setup(&mut state)
        };
        let reply = harness.issue(&group, &grant).await;
        assert_eq!(
            reply.status, 400,
            "case {case}: expected HTTP 400, got {reply:?}"
        );
        assert_eq!(
            reply.error_code(),
            "AccessDeniedException",
            "case {case}: expected AccessDeniedException, got {reply:?}"
        );
        assert_eq!(
            reply.error_message(),
            ACCESS_DENIED_MESSAGE,
            "case {case}: expected the modelled sentence, got {:?}",
            reply.error_message()
        );
        let state = harness.state();
        let state = state.lock();
        assert!(
            state.issued.is_empty(),
            "case {case}: expected a refused call to issue nothing, got {:?}",
            state.issued.keys().collect::<Vec<_>>()
        );
        // The caller's own grant record is untouched by the refusal: nothing is consumed and
        // no status advances because a call was refused.
        assert!(
            state
                .grants
                .contains_key(&capability_grant_arn(PROVISIONED_CAPABILITY_GRANT_NAME)),
            "case {case}: expected the provisioned grant to survive the refusal"
        );
    }
}

/// A required session context key the account's mapping does not set, or sets for someone
/// else, answers `ValidationException` — not `AccessDeniedException`, and not a success.
#[tokio::test]
async fn a_session_context_key_that_does_not_resolve_is_a_validation_exception() {
    for key in REQUIRED_SESSION_CONTEXT_KEYS {
        for (case, resolves_for_someone_else) in [
            (format!("{key} is not set at all"), false),
            (format!("{key} resolves for another principal"), true),
        ] {
            let harness = Harness::new();
            {
                let state = harness.state();
                let mut state = state.lock();
                state.session_context_mapping.resolved_for.remove(key);
                if resolves_for_someone_else {
                    state
                        .session_context_mapping
                        .resolve_for(key, "arn:aws:iam::000000000000:user/someone-else");
                }
            }
            let (group, grant) = provisioned();
            let reply = harness.issue(&group, &grant).await;
            assert_eq!(
                reply.status, 400,
                "case {case}: expected HTTP 400, got {reply:?}"
            );
            assert_eq!(
                reply.error_code(),
                "ValidationException",
                "case {case}: expected ValidationException, got {reply:?}"
            );
            assert_eq!(
                reply.error_message(),
                VALIDATION_MESSAGE,
                "case {case}: expected the modelled sentence, got {:?}",
                reply.error_message()
            );
        }
    }
}

/// A fresh store is provisioned the way the service's success path needs: one access group
/// whose policy allows this emulator's principal, one `ACTIVE`
/// `DELEGATION_AND_ACCESS` grant associated with it, and a delegation that is `ACCEPTED`
/// and has time left.
#[tokio::test]
async fn the_provisioned_records_are_the_ones_the_success_path_resolves() {
    let harness = Harness::new();
    let (group, grant) = provisioned();
    // Touch the store the way a request does, so it is created before it is read.
    let reply = harness.issue(&group, &grant).await;
    assert_eq!(
        reply.status, 200,
        "case the provisioned records: expected HTTP 200, got {reply:?}"
    );
    let state = harness.state();
    let state = state.lock();
    let record = state
        .grants
        .get(&grant)
        .expect("the store holds the provisioned grant");
    for (member, expected, actual) in [
        ("Status", GRANT_STATUS_ACTIVE, record.status.as_str()),
        (
            "Type",
            GRANT_TYPE_DELEGATION_AND_ACCESS,
            record.grant_type.as_str(),
        ),
        (
            "DelegationStatus",
            DELEGATION_STATUS_ACCEPTED,
            record.delegation_status.as_str(),
        ),
        ("AccessGroupArn", group.as_str(), record.access_group_arn.as_str()),
    ] {
        assert_eq!(
            actual, expected,
            "case the provisioned grant's {member}: expected {expected:?}, got {actual:?}"
        );
    }
    assert!(
        state
            .access_groups
            .get(&group)
            .is_some_and(|held| held.grant_arns.contains(&grant)),
        "case the provisioned access group: expected {grant:?} to be associated with it"
    );
}
