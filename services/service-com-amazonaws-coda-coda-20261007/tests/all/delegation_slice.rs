// SPDX-License-Identifier: CC0-1.0

//! The service-provider delegation slice, driven end-to-end over this service's
//! awsJson1_0 wire (`POST /`, `X-Amz-Target: CODA_20261007.<Operation>`) through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! Every assertion reads the response the service computed from its store: no test
//! reaches in to read a record back, so a canned or echoed answer fails. Each suite
//! asserts a RULE over a table of inputs rather than one request; the rows differ along
//! whatever the rule generalises over (target form, capability type, resource family,
//! reference, status).

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_coda_coda_20261007::state::{
    DELEGATION_REQUEST_WINDOW_MILLIS, DELEGATION_STATUS_CANCELLED,
    DELEGATION_STATUS_REQUESTED, DELEGATION_STATUS_REQUEST_EXPIRED,
};
use service_com_amazonaws_coda_coda_20261007::{
    ComAmazonawsCodaCoda20261007State as ServiceState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix this service routes on (`OPERATIONS.md`, wire protocol:
/// "`POST /` with header `X-Amz-Target: CODA_20261007.<OperationName>`").
const TARGET_PREFIX: &str = "CODA_20261007";

/// The media type an awsJson1_0 request is sent under.
const MEDIA_TYPE: &str = "application/x-amz-json-1.0";

/// The SigV4 authorization header every call carries: it names this service in its
/// credential scope (how the router picks a service), and is not verified — the routers
/// these suites build have request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEMULATOR/20261215/us-east-1/coda/aws4_request, \
     SignedHeaders=host;x-amz-target, Signature=unsigned";

/// An Amazon Web Services managed policy ARN of the form `ManagedPolicyArn` declares
/// (`^arn:aws[a-z0-9-]*:iam::aws:policy/([A-Za-z0-9.,+@=_-]+/)*[A-Za-z0-9.,+@=_-]+$`).
const MANAGED_POLICY_ARN: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";

/// One emulator: a single shared engine behind the production router.
struct Emulator {
    router: MultiServiceRouter,
    /// The same engine the service's operations hold, so a suite can age the store the
    /// way the clock would instead of waiting for wall-clock time to pass.
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// One call of `operation` with `body`, answering its status and parsed body.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", MEDIA_TYPE)
            .header("authorization", AUTHORIZATION)
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .body(Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let payload = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    /// `operation` with `body`, asserting a 200 and answering the body.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, payload) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case}: expected {operation} to answer 200, got {status} with {payload}"
        );
        payload
    }

    /// Move a stored delegation's `CreatedAt` and `UpdatedAt` back by `millis`, the way
    /// the clock would have if the call had happened that long ago.
    fn age_delegation(&self, delegation_arn: &str, millis: i64) {
        let state = self.engine.state::<ServiceState>();
        let mut store = state.lock();
        let delegation = store
            .delegations
            .get_mut(delegation_arn)
            .expect("the delegation this suite just created is in the store");
        delegation.created_at_millis -= millis;
        delegation.updated_at_millis -= millis;
    }
}

/// The error code an awsJson1_0 error body carries, without its namespace.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Whether `arn` satisfies this service's ARN pattern for `kind`:
/// `^arn:aws[a-z0-9-]*:coda::(aws|[0-9]{12}):<kind>/[a-z0-9]{1,64}$` (smithy_query:
/// `shape="CapabilityArn,PackageArn,AccessGroupArn,DelegationArn"`).
fn is_coda_arn(arn: &str, kind: &str) -> bool {
    let Some(rest) = arn.strip_prefix("arn:aws") else {
        return false;
    };
    let Some((partition_suffix, rest)) = rest.split_once(":coda::") else {
        return false;
    };
    let Some((account, resource)) = rest.split_once(':') else {
        return false;
    };
    let Some(id) = resource.strip_prefix(&format!("{kind}/")) else {
        return false;
    };
    partition_suffix
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && (account == "aws"
            || (account.len() == 12 && account.bytes().all(|b| b.is_ascii_digit())))
        && (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The string at `path` in `body`, or the empty string.
fn text(body: &Value, path: &[&str]) -> String {
    let mut cursor = body;
    for step in path {
        cursor = &cursor[step];
    }
    cursor.as_str().unwrap_or_default().to_string()
}

/// A `DELEGATION_AND_ACCESS` capability request bundling `MANAGED_POLICY_ARN`.
fn delegation_and_access_capability(name: &str) -> Value {
    json!({
        "Name": name,
        "Type": "DELEGATION_AND_ACCESS",
        "Description": "read-only access",
        "DefaultRoleName": "CodaReadOnly",
        "ManagedPolicyArns": [MANAGED_POLICY_ARN],
        "Tags": { "Team": "service-provider" },
    })
}

/// The whole service-provider script against one emulator: a capability, a package, an
/// access group, a delegation to `target`, then the reads.
async fn run_script(emulator: &Emulator, case: &str, target: &Value) -> (String, Value) {
    let capability = emulator
        .ok(
            case,
            "CreateCapability",
            delegation_and_access_capability(&format!("read-only ({case})")),
        )
        .await;
    let capability_arn = text(&capability, &["Capability", "CapabilityArn"]);
    let package = emulator
        .ok(
            case,
            "CreatePackage",
            json!({ "Name": "starter", "CapabilityArns": [capability_arn] }),
        )
        .await;
    let package_arn = text(&package, &["Package", "PackageArn"]);
    let access_group = emulator
        .ok(
            case,
            "CreateAccessGroup",
            json!({ "Name": "default-group" }),
        )
        .await;
    let access_group_arn = text(&access_group, &["AccessGroup", "AccessGroupArn"]);
    let delegation = emulator
        .ok(
            case,
            "CreateDelegation",
            json!({
                "PackageArn": package_arn,
                "DefaultAccessGroupArn": access_group_arn,
                "Target": target,
                "ExpiresAt": 1_800_000_000,
                "Description": "demo",
            }),
        )
        .await;
    let delegation_arn = text(&delegation, &["Delegation", "DelegationArn"]);
    (delegation_arn, delegation)
}

/// RULE: every create mints an ARN of its own modelled form, persists the record, and a
/// later read of that ARN answers exactly what the create answered.
///
/// The table spans the four resource families, so the rule is asserted for each rather
/// than for the one the script happens to start with.
#[tokio::test]
async fn every_created_resource_is_read_back_unchanged() {
    let emulator = Emulator::new();

    let capability = emulator
        .ok(
            "capability",
            "CreateCapability",
            delegation_and_access_capability("read-only"),
        )
        .await;
    let capability_arn = text(&capability, &["Capability", "CapabilityArn"]);
    let package = emulator
        .ok(
            "package",
            "CreatePackage",
            json!({
                "Name": "starter",
                "CapabilityArns": [capability_arn],
                "Description": "the starter bundle",
            }),
        )
        .await;
    let package_arn = text(&package, &["Package", "PackageArn"]);
    let access_group = emulator
        .ok(
            "access group",
            "CreateAccessGroup",
            json!({ "Name": "default-group", "Tags": { "Tier": "default" } }),
        )
        .await;
    let access_group_arn = text(&access_group, &["AccessGroup", "AccessGroupArn"]);
    let delegation = emulator
        .ok(
            "delegation",
            "CreateDelegation",
            json!({
                "PackageArn": package_arn,
                "DefaultAccessGroupArn": access_group_arn,
                "Target": { "Account": "111122223333" },
                "ExpiresAt": 1_800_000_000,
                "Description": "demo",
            }),
        )
        .await;
    let delegation_arn = text(&delegation, &["Delegation", "DelegationArn"]);

    // (family, ARN kind, created body, member holding the detail, reader, request)
    let rows: [(&str, &str, &Value, &str, &str, Value); 4] = [
        (
            "capability",
            "capability",
            &capability,
            "Capability",
            "GetCapability",
            json!({ "CapabilityArn": capability_arn }),
        ),
        (
            "package",
            "package",
            &package,
            "Package",
            "GetPackage",
            json!({ "PackageArn": package_arn }),
        ),
        (
            "access group",
            "access-group",
            &access_group,
            "AccessGroup",
            "GetAccessGroup",
            json!({ "AccessGroupArn": access_group_arn }),
        ),
        (
            "delegation",
            "delegation",
            &delegation,
            "Delegation",
            "GetDelegation",
            json!({ "DelegationArn": delegation_arn }),
        ),
    ];

    for (case, kind, created, member, reader, request) in rows {
        let arn = created[member][&format!("{member}Arn")]
            .as_str()
            .unwrap_or_default();
        assert!(
            is_coda_arn(arn, kind),
            "case {case}: expected a minted ARN matching the modelled pattern, got {arn:?}"
        );
        let fetched = emulator.ok(case, reader, request).await;
        assert_eq!(
            fetched[member], created[member],
            "case {case}: {reader} must answer the record the create persisted, got \
             {fetched} after {created}"
        );
    }
}

/// RULE: a delegation is created in `REQUESTED` status with its `TargetAccountId` taken
/// from the target the request named, and every member the request set is reported back
/// by a later read.
///
/// The table spans all three `DelegationTarget` variants, which is what the rule
/// generalises over.
#[tokio::test]
async fn a_delegation_reports_the_account_its_target_names() {
    // (case, Target, expected TargetAccountId) — one row per union variant.
    let rows = [
        (
            "account",
            json!({ "Account": "111122223333" }),
            "111122223333",
        ),
        (
            "organization",
            json!({ "Organization": { "ManagementAccountId": "444455556666" } }),
            "444455556666",
        ),
        (
            "organizational units",
            json!({
                "OrganizationalUnits": {
                    "ManagementAccountId": "777788889999",
                    "OrganizationalUnitIds": ["ou-abcd-11111111", "ou-abcd-22222222"],
                }
            }),
            "777788889999",
        ),
    ];

    for (case, target, expected_account) in rows {
        let emulator = Emulator::new();
        let (delegation_arn, created) = run_script(&emulator, case, &target).await;

        assert!(
            is_coda_arn(&delegation_arn, "delegation"),
            "case {case}: expected a minted DelegationArn, got {delegation_arn:?}"
        );
        assert_eq!(
            text(&created, &["Delegation", "Status"]),
            DELEGATION_STATUS_REQUESTED,
            "case {case}: a new delegation starts in {DELEGATION_STATUS_REQUESTED}, got \
             {created}"
        );
        assert_eq!(
            text(&created, &["Delegation", "TargetAccountId"]),
            expected_account,
            "case {case}: expected TargetAccountId {expected_account}, got {created}"
        );

        let fetched = emulator
            .ok(
                case,
                "GetDelegation",
                json!({ "DelegationArn": delegation_arn }),
            )
            .await;
        assert_eq!(
            fetched["Delegation"], created["Delegation"],
            "case {case}: GetDelegation must answer the delegation the create persisted, \
             got {fetched}"
        );
        assert_eq!(
            fetched["Delegation"]["Target"], target,
            "case {case}: the stored Target must be the one the request named, got {fetched}"
        );
    }
}

/// RULE: `GetDelegation` reports the permissions each capability of the offered package
/// provisions, taken from the stored capabilities, with the role name and parameter
/// values the delegation supplied.
#[tokio::test]
async fn a_delegation_reports_the_capabilities_its_package_bundles() {
    let emulator = Emulator::new();

    // Two capabilities, one of each type: the role name is reported only for the one that
    // provisions a role.
    let with_access = emulator
        .ok(
            "with access",
            "CreateCapability",
            json!({
                "Name": "read-only",
                "Type": "DELEGATION_AND_ACCESS",
                "Description": "read-only access",
                "DefaultRoleName": "CodaReadOnly",
                "ManagedPolicyArns": [MANAGED_POLICY_ARN],
                "ParameterDefinitions": [{
                    "Name": "Retention",
                    "Type": "NUMBER",
                    "Description": "days of retention",
                    "IsRequired": true,
                    "Source": "SERVICE_PROVIDER",
                }],
            }),
        )
        .await;
    let with_access_arn = text(&with_access, &["Capability", "CapabilityArn"]);
    let delegation_only = emulator
        .ok(
            "delegation only",
            "CreateCapability",
            json!({ "Name": "audit", "Type": "DELEGATION_ONLY" }),
        )
        .await;
    let delegation_only_arn = text(&delegation_only, &["Capability", "CapabilityArn"]);

    let package = emulator
        .ok(
            "package",
            "CreatePackage",
            json!({
                "Name": "starter",
                "CapabilityArns": [with_access_arn, delegation_only_arn],
            }),
        )
        .await;
    let package_arn = text(&package, &["Package", "PackageArn"]);
    let access_group = emulator
        .ok(
            "access group",
            "CreateAccessGroup",
            json!({ "Name": "default-group" }),
        )
        .await;
    let access_group_arn = text(&access_group, &["AccessGroup", "AccessGroupArn"]);

    let created = emulator
        .ok(
            "delegation",
            "CreateDelegation",
            json!({
                "PackageArn": package_arn,
                "DefaultAccessGroupArn": access_group_arn,
                "Target": { "Account": "111122223333" },
                "ExpiresAt": 1_800_000_000,
                "CapabilityParameters": [{
                    "CapabilityArn": with_access_arn,
                    "RoleName": "CustomerChosenRole",
                    "Parameters": [{ "Name": "Retention", "Value": "30" }],
                }],
            }),
        )
        .await;
    let delegation_arn = text(&created, &["Delegation", "DelegationArn"]);

    let fetched = emulator
        .ok(
            "delegation",
            "GetDelegation",
            json!({ "DelegationArn": delegation_arn }),
        )
        .await;
    let capabilities = fetched["Capabilities"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        capabilities.len(),
        2,
        "case two capabilities: expected one entry per bundled capability, got {fetched}"
    );

    let by_arn: BTreeMap<String, Value> = capabilities
        .iter()
        .map(|entry| (text(entry, &["CapabilityArn"]), entry.clone()))
        .collect();

    let access_entry = by_arn
        .get(&with_access_arn)
        .unwrap_or_else(|| panic!("case with access: {with_access_arn} is missing from {fetched}"));
    assert_eq!(
        text(access_entry, &["CapabilityName"]),
        "read-only",
        "case with access: expected the stored capability's name, got {access_entry}"
    );
    assert_eq!(
        text(access_entry, &["GrantType"]),
        "DELEGATION_AND_ACCESS",
        "case with access: GrantType is the capability's own type, got {access_entry}"
    );
    assert_eq!(
        text(access_entry, &["RoleName"]),
        "CustomerChosenRole",
        "case with access: the delegation's RoleName replaces DefaultRoleName, got \
         {access_entry}"
    );
    assert_eq!(
        access_entry["Parameters"],
        json!([{ "Name": "Retention", "Value": "30" }]),
        "case with access: expected the supplied parameter values, got {access_entry}"
    );
    assert_eq!(
        access_entry["ManagedPolicyArns"],
        json!([MANAGED_POLICY_ARN]),
        "case with access: expected the stored managed policy ARNs, got {access_entry}"
    );

    let only_entry = by_arn.get(&delegation_only_arn).unwrap_or_else(|| {
        panic!("case delegation only: {delegation_only_arn} is missing from {fetched}")
    });
    assert_eq!(
        text(only_entry, &["GrantType"]),
        "DELEGATION_ONLY",
        "case delegation only: GrantType is the capability's own type, got {only_entry}"
    );
    assert!(
        only_entry["RoleName"].is_null(),
        "case delegation only: a capability that provisions no role reports no RoleName, \
         got {only_entry}"
    );
}

/// RULE: cancelling a `REQUESTED` delegation moves it to `CANCELLED` with a later
/// `UpdatedAt`, the change is visible to the next reader, and cancelling it again answers
/// it unchanged; from any other status the call is refused with `ConflictException`.
#[tokio::test]
async fn cancelling_a_requested_delegation_is_persisted_and_repeatable() {
    let emulator = Emulator::new();
    let (delegation_arn, _) =
        run_script(&emulator, "cancel", &json!({ "Account": "111122223333" })).await;

    // Age the record a minute, well inside the request window: the cancel's `UpdatedAt`
    // must then be strictly later than the one the create stamped, without this test
    // depending on how fast the host runs.
    emulator.age_delegation(&delegation_arn, 60_000);
    let created_updated_at = emulator
        .ok(
            "cancel",
            "GetDelegation",
            json!({ "DelegationArn": delegation_arn }),
        )
        .await["Delegation"]["UpdatedAt"]
        .as_f64()
        .unwrap_or_default();

    let cancelled = emulator
        .ok(
            "cancel",
            "CancelDelegation",
            json!({ "DelegationArn": delegation_arn }),
        )
        .await;
    assert_eq!(
        text(&cancelled, &["Delegation", "Status"]),
        DELEGATION_STATUS_CANCELLED,
        "case cancel: expected {DELEGATION_STATUS_CANCELLED}, got {cancelled}"
    );
    let cancelled_updated_at = cancelled["Delegation"]["UpdatedAt"]
        .as_f64()
        .unwrap_or_default();
    assert!(
        cancelled_updated_at > created_updated_at,
        "case cancel: expected UpdatedAt later than {created_updated_at}, got \
         {cancelled_updated_at}"
    );

    let after = emulator
        .ok(
            "cancel",
            "GetDelegation",
            json!({ "DelegationArn": delegation_arn }),
        )
        .await;
    assert_eq!(
        after["Delegation"], cancelled["Delegation"],
        "case cancel: the next reader must see the cancellation, got {after}"
    );

    // "If the delegation is already CANCELLED, the operation returns it unchanged."
    let again = emulator
        .ok(
            "cancel twice",
            "CancelDelegation",
            json!({ "DelegationArn": delegation_arn }),
        )
        .await;
    assert_eq!(
        again["Delegation"], cancelled["Delegation"],
        "case cancel twice: expected the delegation unchanged, got {again}"
    );
}

/// RULE: a delegation the customer neither accepted nor rejected within the documented
/// request window is `REQUEST_EXPIRED` to the next reader, and can no longer be
/// cancelled.
#[tokio::test]
async fn the_request_window_closing_is_visible_to_the_next_reader() {
    // One row comfortably inside the window, one close to its edge but with generous room
    // for however long the calls themselves take, one at the instant it closes, and one
    // far past it.
    let rows = [
        ("inside the window", 60_000_i64, DELEGATION_STATUS_REQUESTED),
        (
            "five seconds before it closes",
            DELEGATION_REQUEST_WINDOW_MILLIS - 5_000,
            DELEGATION_STATUS_REQUESTED,
        ),
        (
            "at the instant it closes",
            DELEGATION_REQUEST_WINDOW_MILLIS,
            DELEGATION_STATUS_REQUEST_EXPIRED,
        ),
        (
            "long past it",
            DELEGATION_REQUEST_WINDOW_MILLIS * 3,
            DELEGATION_STATUS_REQUEST_EXPIRED,
        ),
    ];

    for (case, age_millis, expected_status) in rows {
        let emulator = Emulator::new();
        let (delegation_arn, _) =
            run_script(&emulator, case, &json!({ "Account": "111122223333" })).await;
        emulator.age_delegation(&delegation_arn, age_millis);

        let fetched = emulator
            .ok(
                case,
                "GetDelegation",
                json!({ "DelegationArn": delegation_arn }),
            )
            .await;
        assert_eq!(
            text(&fetched, &["Delegation", "Status"]),
            expected_status,
            "case {case}: expected {expected_status}, got {fetched}"
        );

        let (status, body) = emulator
            .call(
                "CancelDelegation",
                json!({ "DelegationArn": delegation_arn }),
            )
            .await;
        if expected_status == DELEGATION_STATUS_REQUESTED {
            assert_eq!(
                status, 200,
                "case {case}: a delegation still inside the window can be cancelled, got \
                 {status} with {body}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ConflictException"),
                "case {case}: an expired request cannot be cancelled, got {status} with {body}"
            );
        }
    }
}

/// RULE: an operation that names a resource this account does not hold is refused with
/// `ResourceNotFoundException`, naming the resource and its type.
///
/// The table spans every reference the slice resolves, which is what the rule
/// generalises over.
#[tokio::test]
async fn an_unknown_reference_is_refused_as_not_found() {
    let emulator = Emulator::new();
    let (delegation_arn, created) =
        run_script(&emulator, "setup", &json!({ "Account": "111122223333" })).await;
    let package_arn = text(&created, &["Delegation", "PackageArn"]);
    let access_group_arn = text(&created, &["Delegation", "DefaultAccessGroupArn"]);

    // Pattern-valid ARNs of this account that name nothing: the boundary validator
    // accepts them, so the handler is what must refuse them.
    let missing_capability = "arn:aws:coda::000000000000:capability/ffffffffffffffff";
    let missing_package = "arn:aws:coda::000000000000:package/ffffffffffffffff";
    let missing_access_group = "arn:aws:coda::000000000000:access-group/ffffffffffffffff";
    let missing_delegation = "arn:aws:coda::000000000000:delegation/ffffffffffffffff";

    // (case, operation, request, expected ResourceType, expected ResourceId)
    let rows: [(&str, &str, Value, &str, &str); 7] = [
        (
            "CreatePackage with an unknown capability",
            "CreatePackage",
            json!({ "Name": "starter", "CapabilityArns": [missing_capability] }),
            "CAPABILITY",
            missing_capability,
        ),
        (
            "CreateDelegation with an unknown package",
            "CreateDelegation",
            json!({
                "PackageArn": missing_package,
                "DefaultAccessGroupArn": access_group_arn,
                "Target": { "Account": "111122223333" },
                "ExpiresAt": 1_800_000_000,
            }),
            "PACKAGE",
            missing_package,
        ),
        (
            "CreateDelegation with an unknown access group",
            "CreateDelegation",
            json!({
                "PackageArn": package_arn,
                "DefaultAccessGroupArn": missing_access_group,
                "Target": { "Account": "111122223333" },
                "ExpiresAt": 1_800_000_000,
            }),
            "ACCESS_GROUP",
            missing_access_group,
        ),
        (
            "GetDelegation with an unknown delegation",
            "GetDelegation",
            json!({ "DelegationArn": missing_delegation }),
            "DELEGATION",
            missing_delegation,
        ),
        (
            "CancelDelegation with an unknown delegation",
            "CancelDelegation",
            json!({ "DelegationArn": missing_delegation }),
            "DELEGATION",
            missing_delegation,
        ),
        (
            "GetCapability with an unknown capability",
            "GetCapability",
            json!({ "CapabilityArn": missing_capability }),
            "CAPABILITY",
            missing_capability,
        ),
        (
            "GetPackage with an unknown package",
            "GetPackage",
            json!({ "PackageArn": missing_package }),
            "PACKAGE",
            missing_package,
        ),
    ];

    for (case, operation, request, resource_type, resource_id) in rows {
        let (status, body) = emulator.call(operation, request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case}: expected a 400 ResourceNotFoundException, got {status} with {body}"
        );
        assert_eq!(
            text(&body, &["ResourceType"]),
            resource_type,
            "case {case}: expected ResourceType {resource_type}, got {body}"
        );
        assert_eq!(
            text(&body, &["ResourceId"]),
            resource_id,
            "case {case}: expected ResourceId {resource_id}, got {body}"
        );
    }

    // And the delegation that DOES exist is still served, so the table above refuses only
    // what it names.
    emulator
        .ok(
            "existing delegation",
            "GetDelegation",
            json!({ "DelegationArn": delegation_arn }),
        )
        .await;
}

/// RULE: a retried create carrying the `ClientToken` of an earlier one answers that
/// earlier resource instead of minting a second; the same token with different parameters
/// is refused with `ValidationException`.
///
/// The table spans all four creates, which is what the rule generalises over.
#[tokio::test]
async fn a_retried_create_with_the_same_client_token_creates_nothing_new() {
    let emulator = Emulator::new();
    let capability = emulator
        .ok(
            "setup",
            "CreateCapability",
            delegation_and_access_capability("read-only"),
        )
        .await;
    let capability_arn = text(&capability, &["Capability", "CapabilityArn"]);
    let package = emulator
        .ok(
            "setup",
            "CreatePackage",
            json!({ "Name": "starter", "CapabilityArns": [capability_arn] }),
        )
        .await;
    let package_arn = text(&package, &["Package", "PackageArn"]);
    let access_group = emulator
        .ok("setup", "CreateAccessGroup", json!({ "Name": "setup-group" }))
        .await;
    let access_group_arn = text(&access_group, &["AccessGroup", "AccessGroupArn"]);

    // (case, operation, detail member, request, a request differing in one member)
    let rows: [(&str, &str, &str, Value, Value); 4] = [
        (
            "CreateCapability",
            "CreateCapability",
            "Capability",
            json!({ "Name": "retried", "Type": "DELEGATION_ONLY" }),
            json!({ "Name": "retried differently", "Type": "DELEGATION_ONLY" }),
        ),
        (
            "CreatePackage",
            "CreatePackage",
            "Package",
            json!({ "Name": "retried", "CapabilityArns": [capability_arn] }),
            json!({ "Name": "retried differently", "CapabilityArns": [capability_arn] }),
        ),
        (
            "CreateAccessGroup",
            "CreateAccessGroup",
            "AccessGroup",
            json!({ "Name": "retried" }),
            json!({ "Name": "retried differently" }),
        ),
        (
            "CreateDelegation",
            "CreateDelegation",
            "Delegation",
            json!({
                "PackageArn": package_arn,
                "DefaultAccessGroupArn": access_group_arn,
                "Target": { "Account": "111122223333" },
                "ExpiresAt": 1_800_000_000,
            }),
            json!({
                "PackageArn": package_arn,
                "DefaultAccessGroupArn": access_group_arn,
                "Target": { "Account": "444455556666" },
                "ExpiresAt": 1_800_000_000,
            }),
        ),
    ];

    for (case, operation, member, request, different) in rows {
        let token = format!("token-for-{case}");
        let mut first_request = request.clone();
        first_request["ClientToken"] = json!(token);
        let first = emulator.ok(case, operation, first_request.clone()).await;
        let retried = emulator.ok(case, operation, first_request).await;
        assert_eq!(
            retried[member], first[member],
            "case {case}: a retry with the same token and parameters must answer the \
             first result, got {retried} after {first}"
        );

        let mut mismatched = different;
        mismatched["ClientToken"] = json!(token);
        let (status, body) = emulator.call(operation, mismatched).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case}: the same token with different parameters is refused, got \
             {status} with {body}"
        );
    }
}

/// RULE: a `CreateCapability` request whose members cannot hold together is refused with
/// `ValidationException`, and nothing is stored for it.
///
/// The rows span the combinations `CreateCapability$Type` names, plus the policy-template
/// variables it limits.
#[tokio::test]
async fn capability_member_rules_are_enforced_over_the_wire() {
    let emulator = Emulator::new();
    let policy = r#"{"Version":"2012-10-17","Statement":[]}"#;

    // (case, request, accepted)
    let rows: [(&str, Value, bool); 8] = [
        (
            "DELEGATION_AND_ACCESS with neither policy nor managed policies",
            json!({ "Name": "a", "Type": "DELEGATION_AND_ACCESS" }),
            false,
        ),
        (
            "DELEGATION_AND_ACCESS with managed policies",
            json!({
                "Name": "b",
                "Type": "DELEGATION_AND_ACCESS",
                "ManagedPolicyArns": [MANAGED_POLICY_ARN],
            }),
            true,
        ),
        (
            "DELEGATION_AND_ACCESS with an inline policy",
            json!({ "Name": "c", "Type": "DELEGATION_AND_ACCESS", "PolicyDocument": policy }),
            true,
        ),
        (
            "DELEGATION_ONLY on its own",
            json!({ "Name": "d", "Type": "DELEGATION_ONLY" }),
            true,
        ),
        (
            "DELEGATION_ONLY with a default role name",
            json!({ "Name": "e", "Type": "DELEGATION_ONLY", "DefaultRoleName": "CodaRole" }),
            false,
        ),
        (
            "DELEGATION_ONLY with an inline policy",
            json!({ "Name": "f", "Type": "DELEGATION_ONLY", "PolicyDocument": policy }),
            false,
        ),
        (
            "a policy using {{AccountId}}",
            json!({
                "Name": "g",
                "Type": "DELEGATION_AND_ACCESS",
                "PolicyDocument": r#"{"Resource":"arn:aws:s3:::{{AccountId}}-bucket"}"#,
            }),
            true,
        ),
        (
            "a policy using an undeclared variable",
            json!({
                "Name": "h",
                "Type": "DELEGATION_AND_ACCESS",
                "PolicyDocument": r#"{"Resource":"{{params.Missing}}"}"#,
            }),
            false,
        ),
    ];

    for (case, request, accepted) in rows {
        let (status, body) = emulator.call("CreateCapability", request).await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case}: expected the request to be accepted, got {status} with {body}"
            );
            let arn = text(&body, &["Capability", "CapabilityArn"]);
            emulator
                .ok(case, "GetCapability", json!({ "CapabilityArn": arn }))
                .await;
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case}: expected a 400 ValidationException, got {status} with {body}"
            );
        }
    }
}

/// RULE: a delegation's `CapabilityParameters` must name a capability the offered package
/// bundles and supply values its parameter definitions accept.
#[tokio::test]
async fn delegation_capability_parameters_follow_their_definitions() {
    let emulator = Emulator::new();
    let parameterised = emulator
        .ok(
            "setup",
            "CreateCapability",
            json!({
                "Name": "read-only",
                "Type": "DELEGATION_AND_ACCESS",
                "ManagedPolicyArns": [MANAGED_POLICY_ARN],
                "ParameterDefinitions": [{
                    "Name": "Retention",
                    "Type": "NUMBER",
                    "Description": "days of retention",
                    "IsRequired": true,
                    "Source": "SERVICE_PROVIDER",
                }],
            }),
        )
        .await;
    let parameterised_arn = text(&parameterised, &["Capability", "CapabilityArn"]);
    let unbundled = emulator
        .ok(
            "setup",
            "CreateCapability",
            json!({ "Name": "audit", "Type": "DELEGATION_ONLY" }),
        )
        .await;
    let unbundled_arn = text(&unbundled, &["Capability", "CapabilityArn"]);
    let package = emulator
        .ok(
            "setup",
            "CreatePackage",
            json!({ "Name": "starter", "CapabilityArns": [parameterised_arn] }),
        )
        .await;
    let package_arn = text(&package, &["Package", "PackageArn"]);
    let access_group = emulator
        .ok("setup", "CreateAccessGroup", json!({ "Name": "group" }))
        .await;
    let access_group_arn = text(&access_group, &["AccessGroup", "AccessGroupArn"]);

    // (case, CapabilityParameters, accepted)
    let rows: [(&str, Value, bool); 5] = [
        (
            "the required parameter supplied",
            json!([{
                "CapabilityArn": parameterised_arn,
                "Parameters": [{ "Name": "Retention", "Value": "30" }],
            }]),
            true,
        ),
        ("no parameters at all", json!([]), false),
        (
            "a value of the wrong type",
            json!([{
                "CapabilityArn": parameterised_arn,
                "Parameters": [{ "Name": "Retention", "Value": "thirty" }],
            }]),
            false,
        ),
        (
            "a parameter the capability does not declare",
            json!([{
                "CapabilityArn": parameterised_arn,
                "Parameters": [
                    { "Name": "Retention", "Value": "30" },
                    { "Name": "Unknown", "Value": "x" },
                ],
            }]),
            false,
        ),
        (
            "an entry for a capability the package does not bundle",
            json!([
                {
                    "CapabilityArn": parameterised_arn,
                    "Parameters": [{ "Name": "Retention", "Value": "30" }],
                },
                { "CapabilityArn": unbundled_arn, "RoleName": "Other" },
            ]),
            false,
        ),
    ];

    for (case, capability_parameters, accepted) in rows {
        let (status, body) = emulator
            .call(
                "CreateDelegation",
                json!({
                    "PackageArn": package_arn,
                    "DefaultAccessGroupArn": access_group_arn,
                    "Target": { "Account": "111122223333" },
                    "ExpiresAt": 1_800_000_000,
                    "CapabilityParameters": capability_parameters,
                }),
            )
            .await;
        if accepted {
            assert_eq!(
                status, 200,
                "case {case}: expected the delegation to be created, got {status} with {body}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case}: expected a 400 ValidationException, got {status} with {body}"
            );
        }
    }
}

/// Every member this service's model declares for `DelegationDetail` (smithy_query:
/// `query="shape", shape="DelegationDetail"`). A delegation response may carry only
/// these: a member the model does not declare is not part of the shape, however it was
/// spelled in an earlier revision.
const DELEGATION_DETAIL_MEMBERS: &[&str] = &[
    "DelegationArn",
    "PackageArn",
    "TargetAccountId",
    "Status",
    "ExpiresAt",
    "AcceptedAt",
    "RevokedAt",
    "CreatedAt",
    "UpdatedAt",
    "RenewalStatus",
    "ProposedExpiresAt",
    "DefaultAccessGroupArn",
    "Target",
    "Description",
    "TargetName",
    "Tags",
    "RoleTags",
    "AcceptanceAcknowledgments",
];

/// The `DelegationDetail` members the model marks `required`, which every delegation
/// response carries whatever the request set (same smithy_query call as above).
const DELEGATION_DETAIL_REQUIRED_MEMBERS: &[&str] = &[
    "CreatedAt",
    "DelegationArn",
    "ExpiresAt",
    "PackageArn",
    "Status",
    "Target",
    "TargetAccountId",
    "UpdatedAt",
];

/// RULE: a response reports a member only if the service's current model declares it, so
/// every operation that answers a delegation reports exactly the `DelegationDetail`
/// members — each required one, each optional one something has set, and nothing else.
///
/// The table spans the optional members a create can set, which is what the rule
/// generalises over, and each row is asserted on all three operations of the implemented
/// slice that answer a delegation, the mutating one included.
#[tokio::test]
async fn a_delegation_response_carries_only_the_members_the_model_declares() {
    let emulator = Emulator::new();
    let capability = emulator
        .ok(
            "setup",
            "CreateCapability",
            delegation_and_access_capability("read-only"),
        )
        .await;
    let capability_arn = text(&capability, &["Capability", "CapabilityArn"]);
    let package = emulator
        .ok(
            "setup",
            "CreatePackage",
            json!({ "Name": "starter", "CapabilityArns": [capability_arn] }),
        )
        .await;
    let package_arn = text(&package, &["Package", "PackageArn"]);
    let access_group = emulator
        .ok(
            "setup",
            "CreateAccessGroup",
            json!({ "Name": "default-group" }),
        )
        .await;
    let access_group_arn = text(&access_group, &["AccessGroup", "AccessGroupArn"]);

    // (case, the optional input members the request sets)
    let rows: [(&str, Value); 4] = [
        ("no optional member", json!({})),
        ("a description", json!({ "Description": "demo" })),
        (
            "a target name and tags",
            json!({ "TargetName": "Example Customer", "Tags": { "Tier": "gold" } }),
        ),
        (
            "every optional member",
            json!({
                "Description": "demo",
                "TargetName": "Example Customer",
                "Tags": { "Tier": "gold" },
                "RoleTags": { "Owner": "coda" },
            }),
        ),
    ];

    for (case, optional) in rows {
        let supplied = optional
            .as_object()
            .expect("each row's optional members are a JSON object");
        let mut request = json!({
            "PackageArn": package_arn,
            "DefaultAccessGroupArn": access_group_arn,
            "Target": { "Account": "111122223333" },
            "ExpiresAt": 1_800_000_000,
        });
        for (member, value) in supplied {
            request[member.as_str()] = value.clone();
        }

        // The required members are always reported, and `DefaultAccessGroupArn` is
        // reported to the service provider that created the delegation, which every
        // caller of this emulator is. Every other member is reported only once something
        // has set it: the request, an acceptance, a renewal, or a revocation.
        let mut expected: Vec<String> = DELEGATION_DETAIL_REQUIRED_MEMBERS
            .iter()
            .map(|member| (*member).to_string())
            .chain(std::iter::once("DefaultAccessGroupArn".to_string()))
            .chain(supplied.keys().cloned())
            .collect();
        expected.sort();

        let created = emulator.ok(case, "CreateDelegation", request).await;
        let delegation_arn = text(&created, &["Delegation", "DelegationArn"]);
        let fetched = emulator
            .ok(
                case,
                "GetDelegation",
                json!({ "DelegationArn": delegation_arn }),
            )
            .await;
        let cancelled = emulator
            .ok(
                case,
                "CancelDelegation",
                json!({ "DelegationArn": delegation_arn }),
            )
            .await;

        for (operation, body) in [
            ("CreateDelegation", &created),
            ("GetDelegation", &fetched),
            ("CancelDelegation", &cancelled),
        ] {
            let delegation = body["Delegation"].as_object().unwrap_or_else(|| {
                panic!("case {case}: expected {operation} to answer a Delegation, got {body}")
            });
            let mut actual: Vec<String> = delegation.keys().cloned().collect();
            actual.sort();
            for member in &actual {
                assert!(
                    DELEGATION_DETAIL_MEMBERS.contains(&member.as_str()),
                    "case {case}: {operation} reports {member}, which the model does not \
                     declare for DelegationDetail, in {body}"
                );
            }
            assert_eq!(
                actual, expected,
                "case {case}: expected {operation} to report exactly {expected:?}, got \
                 {actual:?} in {body}"
            );
            for (member, value) in supplied {
                assert_eq!(
                    &delegation[member.as_str()],
                    value,
                    "case {case}: {operation} must report the {member} the request set, got \
                     {body}"
                );
            }
        }

        assert_eq!(
            text(&cancelled, &["Delegation", "Status"]),
            DELEGATION_STATUS_CANCELLED,
            "case {case}: expected the cancelled delegation to report \
             {DELEGATION_STATUS_CANCELLED}, got {cancelled}"
        );
    }
}

/// RULE, the other way round: a member the model does not declare is not part of the
/// shape, so a request that spells one neither stores it nor gets it back — the response
/// still carries only the members `DelegationDetail` declares.
///
/// The table spans the member names an earlier revision of this service's model carried
/// on these shapes and the current one does not (smithy_query:
/// `query="shape", shape="CreateDelegationInput,DelegationDetail"` declares neither).
#[tokio::test]
async fn a_member_the_model_does_not_declare_is_neither_stored_nor_reported() {
    let emulator = Emulator::new();
    let capability = emulator
        .ok(
            "setup",
            "CreateCapability",
            delegation_and_access_capability("read-only"),
        )
        .await;
    let capability_arn = text(&capability, &["Capability", "CapabilityArn"]);
    let package = emulator
        .ok(
            "setup",
            "CreatePackage",
            json!({ "Name": "starter", "CapabilityArns": [capability_arn] }),
        )
        .await;
    let package_arn = text(&package, &["Package", "PackageArn"]);
    let access_group = emulator
        .ok(
            "setup",
            "CreateAccessGroup",
            json!({ "Name": "default-group" }),
        )
        .await;
    let access_group_arn = text(&access_group, &["AccessGroup", "AccessGroupArn"]);

    for member in ["Message", "StatusReason"] {
        let mut request = json!({
            "PackageArn": package_arn,
            "DefaultAccessGroupArn": access_group_arn,
            "Target": { "Account": "111122223333" },
            "ExpiresAt": 1_800_000_000,
        });
        request[member] = json!("a value the model has no member for");

        let (status, created) = emulator.call("CreateDelegation", request).await;
        assert_eq!(
            status, 200,
            "case {member}: a member the model does not declare is ignored, so the create \
             still succeeds, got {status} with {created}"
        );
        let delegation_arn = text(&created, &["Delegation", "DelegationArn"]);
        let fetched = emulator
            .ok(
                member,
                "GetDelegation",
                json!({ "DelegationArn": delegation_arn }),
            )
            .await;
        for (operation, body) in [("CreateDelegation", &created), ("GetDelegation", &fetched)] {
            assert!(
                body["Delegation"][member].is_null(),
                "case {member}: {operation} must not report {member}, which the model does \
                 not declare, got {body}"
            );
        }
    }
}
