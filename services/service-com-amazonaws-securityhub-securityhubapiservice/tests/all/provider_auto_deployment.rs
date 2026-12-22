// SPDX-License-Identifier: CC0-1.0

//! The Extended plan AUTO DEPLOYMENT plane end to end: provider tenants, the provider
//! deployments inside them, and the provider's own answer to a provisioning request.
//!
//! RULES under test, each over a SET of inputs rather than one request:
//!
//! * a created resource of this plane is backed by state its own read reports — the same
//!   identity, the same configuration and the status the provisioning it started is in;
//! * the identifier and ARN of one are this service's own (the id's modelled pattern, the
//!   service's ARN namespace), and every `date-time` member travels as an RFC 3339 string;
//! * a resource whose current status does not admit a call is refused with the shape that
//!   call models for it, and an id that names nothing is refused as not found;
//! * a repeat of one request (the same `ClientToken`) answers the first request's result
//!   rather than making a second resource;
//! * a list reports what the creates made, oldest first, paged by `MaxResults` with a token
//!   nothing else can read.

use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the test signs for; the handlers read it out of the SigV4 credential scope,
/// exactly as a signed SDK request carries it.
const REGION: &str = "us-east-1";

/// The account every emulated caller presents.
const ACCOUNT_ID: &str = "000000000000";

/// How long a status transition of this plane takes to fall due, as the service states it.
const SPAN: Duration = Duration::from_secs(3);

/// How long a poll waits for a status the clock owes: far above the spans a chain needs, so
/// a loaded host does not decide the outcome. The test waits for the CONDITION, never for a
/// fixed time.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll pauses before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One emulator with the Security Hub service mounted, driven over HTTP.
struct Harness {
    router: MultiServiceRouter,
    /// The same engine the service is mounted on, so a test can read the provisioning
    /// `MessageId` Security Hub would have sent the product's provider out of band — no
    /// operation reports it, because only the provider is told.
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_securityhub_securityhubapiservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// The `MessageId` of the provisioning request Security Hub sent the provider for the
    /// tenant `tenant_id`.
    fn tenant_provisioning_message_id(&self, tenant_id: &str) -> String {
        use service_com_amazonaws_securityhub_securityhubapiservice::state;

        let held = state::service_state(&*self.engine).expect("the service's own store");
        let store = held.lock();
        let hub = (ACCOUNT_ID.to_string(), REGION.to_string());
        store
            .provider_tenants
            .get(&state::auto_deployment_key(&hub, tenant_id))
            .map(|tenant| tenant.provisioning_message_id.clone())
            .unwrap_or_else(|| panic!("the store holds the tenant {tenant_id}"))
    }

    /// Dispatch one request and return `(status, parsed body)`.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let serialized = body.map(|b| serde_json::to_vec(&b).expect("serializable request body"));
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261029/{REGION}/securityhub/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(serialized.unwrap_or_default()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Dispatch one request, assert the status the model declares for it, and answer the body.
    async fn expect(
        &self,
        case: &str,
        expected: u16,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Value {
        let (status, parsed) = self.call(method, path, body).await;
        assert_eq!(
            status, expected,
            "case {case:?}: {method} {path} expected {expected}, got {status} with {parsed}"
        );
        parsed
    }

    /// Create one provider tenant for `product_id` and answer its response body.
    async fn create_tenant(&self, case: &str, product_id: &str) -> Value {
        self.expect(
            case,
            201,
            "POST",
            "/providertenants",
            Some(json!({
                "ProductId": product_id,
                "TenantData": [{ "Key": "OrganizationName", "Value": "Example" }],
            })),
        )
        .await
    }

    /// Look again until `member` of the resource at `path` reads `expected`, or the deadline
    /// passes. Answers the body the condition held on, so a caller asserts the rest of it.
    ///
    /// The wait is for the CONDITION: a host that runs the spans slower only loops more.
    async fn poll_until(&self, case: &str, path: &str, member: &str, expected: &str) -> Value {
        let started = std::time::Instant::now();
        let mut last = Value::Null;
        while started.elapsed() < POLL_DEADLINE {
            let (status, body) = self.call("GET", path, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GET {path} expected 200 while polling, got {status} with {body}"
            );
            if body[member].as_str() == Some(expected) {
                return body;
            }
            last = body;
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        panic!("case {case:?}: {member} never reached {expected}; last read {last}");
    }
}

/// The instant a `date-time` member carries, after asserting its WIRE FORM: a JSON string in
/// the canonical RFC 3339 rendering of that instant, never a bare epoch number.
fn date_time_of(case: &str, member: &str, value: &Value) -> DateTime {
    assert!(
        !value.is_number(),
        "case {case:?}: {member} is modelled @timestampFormat(\"date-time\"), so it must be an \
         RFC 3339 string and never an epoch number, got {value:?}"
    );
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} is modelled @timestampFormat(\"date-time\"), so it must be \
             a JSON string, got {value:?}"
        )
    });
    let parsed = DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must be a readable RFC 3339 instant, got {text:?}: {error}")
    });
    assert!(
        parsed.secs() > 0,
        "case {case:?}: {member} must name an instant after the epoch, got {text:?}"
    );
    parsed
}

/// Assert that `id` satisfies `AutoDeploymentResourceId`'s own pattern (`^[a-z0-9]{1,64}$`)
/// and that `arn` is the ARN this service mints for `resource_type` under that id.
fn assert_identity(case: &str, id: &Value, arn: &Value, resource_type: &str) -> String {
    let id = id
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the response carries no identifier: {id:?}"));
    assert!(
        !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()),
        "case {case:?}: the identifier must satisfy ^[a-z0-9]{{1,64}}$, got {id:?}"
    );
    let expected = format!("arn:aws:securityhub:{REGION}:{ACCOUNT_ID}:{resource_type}/{id}");
    assert_eq!(
        arn.as_str().unwrap_or_default(),
        expected,
        "case {case:?}: expected the ARN this service mints, got {arn:?}"
    );
    id.to_string()
}

/// The client-input error a refusal names, whichever envelope carried it: this service's own
/// sentence names it in `Code`, and the framework's counted constraint envelope — which is
/// what refuses a value outside a modelled constraint before a handler runs — names it in
/// `__type`.
fn refused_code(refused: &Value) -> String {
    refused["Code"]
        .as_str()
        .or_else(|| refused["__type"].as_str())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// RULE: a created provider tenant is backed by state its own read reports, under an identity
/// and in a wire form this service mints; the organization holds one tenant per product; and a
/// repeat of one create answers the first one's result.
///
/// The rows span what the rule generalises over: the product a tenant is for, how much tenant
/// data it carries, and which encryption choice the request states (none at all, an Amazon Web
/// Services owned key, a customer managed key named by id).
#[tokio::test]
async fn a_created_provider_tenant_is_backed_by_the_read_of_it() {
    let harness = Harness::new();
    let key_id = "1234abcd-12ab-34cd-56ef-1234567890ab";
    let cases: [(&str, Value, &str, Option<&str>); 3] = [
        (
            "no encryption choice",
            json!({ "ProductId": "example-product-a" }),
            "AWS_OWNED_KEY",
            None,
        ),
        (
            "an Amazon Web Services owned key",
            json!({
                "ProductId": "example-product-b",
                "EncryptionKeyType": "AWS_OWNED_KEY",
                "TenantData": [{ "Key": "OrganizationName", "Value": "Example" }],
            }),
            "AWS_OWNED_KEY",
            None,
        ),
        (
            "a customer managed key",
            json!({
                "ProductId": "example-product-c",
                "KmsEncryptionKeyId": key_id,
                "TenantData": [
                    { "Key": "OrganizationName", "Value": "Example" },
                    { "Key": "ContactEmail", "Value": "security@example.com" },
                ],
            }),
            "CUSTOMER_MANAGED_KEY",
            Some(key_id),
        ),
    ];

    for (case, request, expected_key_type, expected_key) in cases {
        let created = harness
            .expect(case, 201, "POST", "/providertenants", Some(request.clone()))
            .await;
        let tenant_id = assert_identity(
            case,
            &created["TenantId"],
            &created["TenantArn"],
            "providertenant",
        );
        assert_eq!(
            created["TenantStatus"], "PROVIDER_PROVISIONING_IN_PROGRESS",
            "case {case:?}: the provider provisions a fresh tenant, got {created}"
        );
        assert_eq!(
            created["EncryptionKeyType"], expected_key_type,
            "case {case:?}: expected {expected_key_type}, got {created}"
        );
        match expected_key {
            Some(named) => assert_eq!(
                created["KmsEncryptionKeyArn"]
                    .as_str()
                    .unwrap_or_default(),
                format!("arn:aws:kms:{REGION}:{ACCOUNT_ID}:key/{named}"),
                "case {case:?}: a customer managed key is reported as its ARN, got {created}"
            ),
            None => assert!(
                created["KmsEncryptionKeyArn"].is_null(),
                "case {case:?}: an Amazon Web Services owned key names no key ARN, got {created}"
            ),
        }
        let created_at = date_time_of(case, "CreatedAt", &created["CreatedAt"]);
        date_time_of(case, "UpdatedAt", &created["UpdatedAt"]);

        // The read is what makes the create a fact: the same resource, member for member.
        let read = harness
            .expect(
                case,
                200,
                "GET",
                &format!("/providertenants/{tenant_id}"),
                None,
            )
            .await;
        for member in [
            "TenantId",
            "TenantArn",
            "ProductId",
            "TenantData",
            "EncryptionKeyType",
            "KmsEncryptionKeyArn",
            "CreatedAt",
        ] {
            assert_eq!(
                read[member], created[member],
                "case {case:?}: {member} must read back as the create answered it, got {read}"
            );
        }
        assert_eq!(
            date_time_of(case, "CreatedAt", &read["CreatedAt"]).secs(),
            created_at.secs(),
            "case {case:?}: CreatedAt is stable across reads, got {read}"
        );

        // "Your organization can have only one tenant for each product."
        let product = request["ProductId"].as_str().unwrap_or_default();
        let conflict = harness
            .expect(
                case,
                409,
                "POST",
                "/providertenants",
                Some(json!({ "ProductId": product })),
            )
            .await;
        assert_eq!(
            conflict["Message"].as_str().unwrap_or_default(),
            format!(
                "A provider tenant already exists for the product ID: {product}. Delete the \
                 tenant before creating a new one."
            ),
            "case {case:?}: expected the conflict Security Hub words for a second tenant, got \
             {conflict}"
        );
    }

    // A repeat of one request answers the first request's result rather than a second tenant.
    let repeated = json!({
        "ProductId": "example-product-d",
        "ClientToken": "token-repeated",
    });
    let first = harness
        .expect(
            "a repeated create",
            201,
            "POST",
            "/providertenants",
            Some(repeated.clone()),
        )
        .await;
    let again = harness
        .expect(
            "a repeated create",
            201,
            "POST",
            "/providertenants",
            Some(repeated),
        )
        .await;
    assert_eq!(
        again["TenantId"], first["TenantId"],
        "case \"a repeated create\": the same ClientToken answers the first tenant, got {again}"
    );

    // An id that names no tenant of this account is not found, whatever it looks like.
    for unknown in ["0123456789abcdef", "deadbeef"] {
        let missing = harness
            .expect(
                unknown,
                404,
                "GET",
                &format!("/providertenants/{unknown}"),
                None,
            )
            .await;
        assert_eq!(
            missing["Message"].as_str().unwrap_or_default(),
            format!("A provider tenant with the provided TenantId: {unknown} does not exist."),
            "case {unknown:?}: expected the not-found Security Hub words, got {missing}"
        );
    }
}

/// RULE: a provider deployment is backed by the read of it, runs through one status per level
/// of the chain it depends on, and reports the configuration the create and the updates left
/// on it.
///
/// The rows span the two deployment modes: one Security Hub starts itself and one the caller
/// starts with `StartProviderDeployment`.
#[tokio::test]
async fn a_provider_deployment_runs_to_deployed_through_its_own_reads() {
    let harness = Harness::new();
    let tenant = harness.create_tenant("the tenant", "example-product").await;
    let tenant_id = tenant["TenantId"].as_str().unwrap_or_default().to_string();
    // The provider provisions the tenant before a deployment of it can be deployed.
    harness
        .poll_until(
            "the tenant",
            &format!("/providertenants/{tenant_id}"),
            "TenantStatus",
            "PROVIDER_PROVISIONING_COMPLETED",
        )
        .await;

    for mode in ["ENABLED", "DISABLED"] {
        let case = format!("AutoDeploymentMode {mode}");
        let created = harness
            .expect(
                &case,
                201,
                "POST",
                "/providerdeployments",
                Some(json!({
                    "TenantId": tenant_id,
                    "CapabilityId": "EXAMPLE_CAPABILITY",
                    "DeploymentTargets": {
                        "TargetType": "ORGANIZATIONAL_UNITS",
                        "OrganizationalUnitIds": ["ou-exam-00000000"],
                    },
                    "TargetRegions": [REGION, "eu-west-2"],
                    "DeploymentParameters": [{ "Key": "LogLevel", "Value": "INFO" }],
                    "AutoDeploymentMode": mode,
                    "InvokerRoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/invoker"),
                })),
            )
            .await;
        let deployment_id = assert_identity(
            &case,
            &created["DeploymentId"],
            &created["DeploymentArn"],
            "providerdeployment",
        );
        let path = format!("/providerdeployments/{deployment_id}");
        assert_eq!(
            created["DeploymentStatus"], "CAPABILITY_PROVISIONING_IN_PROGRESS",
            "case {case:?}: the provider provisions the capability first, got {created}"
        );
        assert_eq!(
            created["ProductId"], tenant["ProductId"],
            "case {case:?}: a deployment reports the product of its tenant, got {created}"
        );
        assert_eq!(
            created["CapabilityVersion"].as_str().unwrap_or_default(),
            "1",
            "case {case:?}: the deployment reports the version of the capability template it \
             uses, got {created}"
        );
        assert!(
            created["StartedAt"].is_null(),
            "case {case:?}: a deployment nothing has started reports no StartedAt, got {created}"
        );
        date_time_of(&case, "CreatedAt", &created["CreatedAt"]);

        // The read reports the configuration the create stored, member for member.
        let read = harness.expect(&case, 200, "GET", &path, None).await;
        for member in [
            "DeploymentId",
            "DeploymentArn",
            "TenantId",
            "ProductId",
            "CapabilityId",
            "CapabilityVersion",
            "DeploymentTargets",
            "TargetRegions",
            "DeploymentParameters",
            "AutoDeploymentMode",
            "InvokerRoleArn",
            "CreatedAt",
        ] {
            assert_eq!(
                read[member], created[member],
                "case {case:?}: {member} must read back as the create answered it, got {read}"
            );
        }

        // A deployment can only be started once the tenant is ready and the capability is
        // provisioned, which is the status the chain stops at for a caller to act on.
        let pending = harness
            .poll_until(&case, &path, "DeploymentStatus", "PENDING_DEPLOYMENT")
            .await;
        assert_eq!(
            pending["TenantId"], created["TenantId"],
            "case {case:?}: the deployment still belongs to its tenant, got {pending}"
        );

        let deployed = if mode == "ENABLED" {
            // "If AutoDeploymentMode is ENABLED, Security Hub starts it for you."
            harness
                .poll_until(&case, &path, "DeploymentStatus", "DEPLOYED")
                .await
        } else {
            // "You start the deployment with StartProviderDeployment."
            let started = harness
                .expect(&case, 202, "POST", &format!("{path}/start"), None)
                .await;
            assert_eq!(
                started["DeploymentStatus"], "DEPLOYING",
                "case {case:?}: the start puts the deployment into DEPLOYING, got {started}"
            );
            date_time_of(&case, "StartedAt", &started["StartedAt"]);
            harness
                .poll_until(&case, &path, "DeploymentStatus", "DEPLOYED")
                .await
        };
        let started_at = date_time_of(&case, "StartedAt", &deployed["StartedAt"]);
        let created_at = date_time_of(&case, "CreatedAt", &deployed["CreatedAt"]);
        let updated_at = date_time_of(&case, "UpdatedAt", &deployed["UpdatedAt"]);
        assert!(
            started_at.as_nanos() >= created_at.as_nanos()
                && updated_at.as_nanos() >= started_at.as_nanos(),
            "case {case:?}: the deployment started after it was created and was updated after \
             it started, got {deployed}"
        );
        assert!(
            deployed["DeploymentResourceArn"].is_null()
                && deployed["DeploymentRequestToken"].is_null(),
            "case {case:?}: the emulator creates no CloudFormation stack, so it names none, \
             got {deployed}"
        );

        // "Specify only the parameters that you want to change": what the update names moves,
        // what it leaves out stays, and the status is left where it is.
        let updated = harness
            .expect(
                &case,
                200,
                "PATCH",
                &path,
                Some(json!({ "TargetRegions": [REGION] })),
            )
            .await;
        assert_eq!(
            updated["TargetRegions"],
            json!([REGION]),
            "case {case:?}: the update replaces the Regions it names, got {updated}"
        );
        assert_eq!(
            updated["DeploymentParameters"], created["DeploymentParameters"],
            "case {case:?}: a member the update leaves out keeps its value, got {updated}"
        );
        assert_eq!(
            updated["DeploymentStatus"], "DEPLOYED",
            "case {case:?}: an update does not change the resources in the accounts, so the \
             status stays, got {updated}"
        );

        // The deletion of a deployment that RAN has resources to take down, so it runs
        // asynchronously: "For a new request, the value is DELETING if you started the
        // deployment before, or DELETED if you didn't."
        let deleting = harness.expect(&case, 202, "DELETE", &path, None).await;
        assert_eq!(
            deleting["DeploymentStatus"], "DELETING",
            "case {case:?}: a deployment that started before enters DELETING, got {deleting}"
        );
        harness
            .poll_until(&case, &path, "DeploymentStatus", "DELETED")
            .await;
        let listed = harness
            .expect(&case, 200, "GET", "/providerdeployments", None)
            .await;
        let remaining = listed["ProviderDeployments"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item["DeploymentId"].as_str() == Some(deployment_id.as_str()))
                    .count()
            })
            .unwrap_or_default();
        assert_eq!(
            remaining, 0,
            "case {case:?}: a deleted deployment is not listed, got {listed}"
        );
    }
}

/// RULE: a call a resource's current status does not admit is refused with the shape that call
/// models for it, in the words Security Hub states for that class — and the refusal leaves the
/// resource as it was.
///
/// The rows span the resource addressed (a tenant, a deployment), the call refused (an update,
/// a delete, a start) and the status that refuses it.
#[tokio::test]
async fn a_status_that_does_not_admit_a_call_refuses_it() {
    let harness = Harness::new();
    let tenant = harness.create_tenant("the tenant", "example-product").await;
    let tenant_id = tenant["TenantId"].as_str().unwrap_or_default().to_string();
    let tenant_path = format!("/providertenants/{tenant_id}");

    // "You can update a tenant only if its status is PROVIDER_PROVISIONING_COMPLETED or
    // PROVIDER_PROVISIONING_FAILED", and "You can't delete a tenant if its status is
    // PROVIDER_PROVISIONING_IN_PROGRESS": both hold while the provider is provisioning it.
    for (case, method, action) in [
        ("an update while provisioning", "PATCH", "updated"),
        ("a delete while provisioning", "DELETE", "deleted"),
    ] {
        let refused = harness
            .expect(case, 409, method, &tenant_path, Some(json!({})))
            .await;
        assert_eq!(
            refused["Message"].as_str().unwrap_or_default(),
            format!(
                "The provider tenant {tenant_id} can't be {action} while its TenantStatus is \
                 PROVIDER_PROVISIONING_IN_PROGRESS."
            ),
            "case {case:?}: expected the conflict for the status that refuses it, got {refused}"
        );
    }
    let unchanged = harness.expect("unchanged", 200, "GET", &tenant_path, None).await;
    assert_eq!(
        unchanged["TenantStatus"], "PROVIDER_PROVISIONING_IN_PROGRESS",
        "case \"unchanged\": a refused call leaves the tenant as it was, got {unchanged}"
    );

    harness
        .poll_until(
            "the tenant",
            &tenant_path,
            "TenantStatus",
            "PROVIDER_PROVISIONING_COMPLETED",
        )
        .await;
    let deployment = harness
        .expect(
            "the deployment",
            201,
            "POST",
            "/providerdeployments",
            Some(json!({
                "TenantId": tenant_id,
                "CapabilityId": "EXAMPLE_CAPABILITY",
                "DeploymentTargets": {
                    "TargetType": "ALL_ACCOUNTS",
                    "OrganizationalUnitIds": ["r-exam"],
                },
                "TargetRegions": [REGION],
                "InvokerRoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/invoker"),
            })),
        )
        .await;
    let deployment_id = deployment["DeploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let deployment_path = format!("/providerdeployments/{deployment_id}");

    // "You can start a deployment if its status is PENDING_DEPLOYMENT, DEPLOYED, or
    // DEPLOY_FAILED": a capability still being provisioned is none of them.
    let refused_start = harness
        .expect(
            "a start while provisioning",
            409,
            "POST",
            &format!("{deployment_path}/start"),
            None,
        )
        .await;
    assert_eq!(
        refused_start["Message"].as_str().unwrap_or_default(),
        format!(
            "The provider deployment {deployment_id} can't be started while its DeploymentStatus \
             is CAPABILITY_PROVISIONING_IN_PROGRESS."
        ),
        "case \"a start while provisioning\": expected the conflict for that status, got \
         {refused_start}"
    );

    // "Delete all provider deployments of the tenant before you delete the tenant."
    let refused_delete = harness
        .expect("a tenant with deployments", 409, "DELETE", &tenant_path, None)
        .await;
    assert_eq!(
        refused_delete["Message"].as_str().unwrap_or_default(),
        format!(
            "The provider tenant {tenant_id} has 1 provider deployment(s). Delete all provider \
             deployments of the tenant before you delete the tenant."
        ),
        "case \"a tenant with deployments\": expected the conflict naming the deployments left, \
         got {refused_delete}"
    );

    // Once the deployment is gone the tenant goes too, and the delete reports the status it
    // left the tenant in.
    harness
        .expect("the deployment", 202, "DELETE", &deployment_path, None)
        .await;
    harness
        .poll_until(
            "the deployment",
            &deployment_path,
            "DeploymentStatus",
            "DELETED",
        )
        .await;
    let deleted = harness
        .expect("the tenant", 200, "DELETE", &tenant_path, None)
        .await;
    assert_eq!(
        deleted["TenantStatus"], "DELETED",
        "case \"the tenant\": the delete reports the status it left the tenant in, got {deleted}"
    );
    let listed = harness
        .expect("the tenant", 200, "GET", "/providertenants", None)
        .await;
    assert_eq!(
        listed["ProviderTenants"],
        json!([]),
        "case \"the tenant\": a deleted tenant is not listed, got {listed}"
    );

    // An id that names no deployment of this account is not found, for every call that
    // addresses one.
    for (case, method, path) in [
        ("a read", "GET", format!("/providerdeployments/{deployment_id}x")),
        ("an update", "PATCH", format!("/providerdeployments/{deployment_id}x")),
        ("a start", "POST", format!("/providerdeployments/{deployment_id}x/start")),
        ("a delete", "DELETE", format!("/providerdeployments/{deployment_id}x")),
    ] {
        let missing = harness
            .expect(case, 404, method, &path, Some(json!({})))
            .await;
        assert_eq!(
            missing["Message"].as_str().unwrap_or_default(),
            format!(
                "A provider deployment with the provided DeploymentId: {deployment_id}x does \
                 not exist."
            ),
            "case {case:?}: expected the not-found Security Hub words, got {missing}"
        );
    }
}

/// RULE: a request whose members contradict each other, or whose list breaks what the member
/// documents, is refused as a validation failure and nothing is stored.
///
/// The rows span the member pair or list at fault: the two encryption members, the target
/// type against the ids it is given, and the Region list's uniqueness.
#[tokio::test]
async fn a_request_that_contradicts_itself_is_refused() {
    let harness = Harness::new();
    let tenant = harness.create_tenant("the tenant", "example-product").await;
    let tenant_id = tenant["TenantId"].as_str().unwrap_or_default().to_string();

    let tenant_cases: [(&str, Value); 3] = [
        (
            "a customer managed key with no key named",
            json!({
                "ProductId": "example-product-x",
                "EncryptionKeyType": "CUSTOMER_MANAGED_KEY",
            }),
        ),
        (
            "an Amazon Web Services owned key with a key named",
            json!({
                "ProductId": "example-product-y",
                "EncryptionKeyType": "AWS_OWNED_KEY",
                "KmsEncryptionKeyId": "1234abcd-12ab-34cd-56ef-1234567890ab",
                "TenantData": [{ "Key": "OrganizationName", "Value": "Example" }],
            }),
        ),
        (
            "a key named with no tenant data",
            json!({
                "ProductId": "example-product-z",
                "KmsEncryptionKeyId": "1234abcd-12ab-34cd-56ef-1234567890ab",
            }),
        ),
    ];
    for (case, request) in tenant_cases {
        let refused = harness
            .expect(case, 400, "POST", "/providertenants", Some(request))
            .await;
        assert_eq!(
            refused_code(&refused),
            "ValidationException",
            "case {case:?}: expected the client-input error this operation models, got {refused}"
        );
    }

    let deployment_cases: [(&str, Value); 3] = [
        (
            "every account under an organizational unit",
            json!({
                "TargetType": "ALL_ACCOUNTS",
                "OrganizationalUnitIds": ["ou-exam-00000000"],
            }),
        ),
        (
            "every account under two roots",
            json!({
                "TargetType": "ALL_ACCOUNTS",
                "OrganizationalUnitIds": ["r-exam", "r-twoo"],
            }),
        ),
        (
            "a target type the model does not declare",
            json!({
                "TargetType": "EVERY_ACCOUNT",
                "OrganizationalUnitIds": ["r-exam"],
            }),
        ),
    ];
    for (case, targets) in deployment_cases {
        let refused = harness
            .expect(
                case,
                400,
                "POST",
                "/providerdeployments",
                Some(json!({
                    "TenantId": tenant_id,
                    "CapabilityId": "EXAMPLE_CAPABILITY",
                    "DeploymentTargets": targets,
                    "TargetRegions": [REGION],
                    "InvokerRoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/invoker"),
                })),
            )
            .await;
        assert_eq!(
            refused_code(&refused),
            "ValidationException",
            "case {case:?}: expected the client-input error this operation models, got {refused}"
        );
    }

    // "specify 1–50 unique Regions".
    let repeated = harness
        .expect(
            "a repeated Region",
            400,
            "POST",
            "/providerdeployments",
            Some(json!({
                "TenantId": tenant_id,
                "CapabilityId": "EXAMPLE_CAPABILITY",
                "DeploymentTargets": {
                    "TargetType": "ALL_ACCOUNTS",
                    "OrganizationalUnitIds": ["r-exam"],
                },
                "TargetRegions": [REGION, REGION],
                "InvokerRoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/invoker"),
            })),
        )
        .await;
    assert_eq!(
        repeated["Message"].as_str().unwrap_or_default(),
        format!("TargetRegions must name unique Regions, got {REGION} more than once"),
        "case \"a repeated Region\": expected the refusal to name the Region it repeated, got \
         {repeated}"
    );

    // A `TenantId` that names no tenant has nothing to deploy a capability of.
    let missing = harness
        .expect(
            "an unknown tenant",
            404,
            "POST",
            "/providerdeployments",
            Some(json!({
                "TenantId": "0123456789abcdef",
                "CapabilityId": "EXAMPLE_CAPABILITY",
                "DeploymentTargets": {
                    "TargetType": "ALL_ACCOUNTS",
                    "OrganizationalUnitIds": ["r-exam"],
                },
                "TargetRegions": [REGION],
                "InvokerRoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/invoker"),
            })),
        )
        .await;
    assert_eq!(
        missing["Message"].as_str().unwrap_or_default(),
        "A provider tenant with the provided TenantId: 0123456789abcdef does not exist.",
        "case \"an unknown tenant\": expected the not-found Security Hub words, got {missing}"
    );

    // Nothing the refusals named was stored.
    let listed = harness
        .expect("nothing stored", 200, "GET", "/providertenants", None)
        .await;
    assert_eq!(
        listed["ProviderTenants"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "case \"nothing stored\": only the tenant that was accepted is listed, got {listed}"
    );
    let deployments = harness
        .expect("nothing stored", 200, "GET", "/providerdeployments", None)
        .await;
    assert_eq!(
        deployments["ProviderDeployments"],
        json!([]),
        "case \"nothing stored\": no refused deployment was stored, got {deployments}"
    );
}

/// RULE: the store holds a finite number of this plane's resources per account and Region, so
/// a caller cannot grow it without end — the create past that ceiling is refused and nothing
/// is stored for it.
///
/// The row that matters is the boundary: the create that fills the ceiling is served and the
/// next one is not, whatever product it names.
#[tokio::test]
async fn a_create_past_the_ceiling_is_refused() {
    use service_com_amazonaws_securityhub_securityhubapiservice::state::MAX_PROVIDER_TENANTS;

    let harness = Harness::new();
    for index in 0..MAX_PROVIDER_TENANTS {
        harness
            .create_tenant(
                &format!("tenant {index}"),
                &format!("example-product-{index}"),
            )
            .await;
    }
    let refused = harness
        .expect(
            "one past the ceiling",
            409,
            "POST",
            "/providertenants",
            Some(json!({ "ProductId": "example-product-one-too-many" })),
        )
        .await;
    assert_eq!(
        refused["Message"].as_str().unwrap_or_default(),
        format!(
            "this emulator holds at most {MAX_PROVIDER_TENANTS} provider tenants per account and \
             Region"
        ),
        "case \"one past the ceiling\": expected the refusal naming the bound, got {refused}"
    );
    let listed = harness
        .expect(
            "one past the ceiling",
            200,
            "GET",
            "/providertenants?MaxResults=100",
            None,
        )
        .await;
    assert_eq!(
        listed["ProviderTenants"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        MAX_PROVIDER_TENANTS,
        "case \"one past the ceiling\": the refused create stored nothing, got {listed}"
    );

    // "The default value is 25": a call that names no MaxResults is served one page of that
    // size, which only a set larger than it can show.
    let defaulted = harness
        .expect("the default page", 200, "GET", "/providertenants", None)
        .await;
    assert_eq!(
        defaulted["ProviderTenants"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default(),
        25,
        "case \"the default page\": expected the documented default page size, got {defaulted}"
    );
    assert!(
        defaulted["NextToken"].is_string(),
        "case \"the default page\": tenants remain past the page, so it carries a token, got \
         {defaulted}"
    );
}

/// RULE: what a delete leaves a provider deployment in is decided by whether that deployment
/// ever ran — "For a new request, the value is `DELETING` if you started the deployment
/// before, or `DELETED` if you didn't" — because a deployment that never ran deployed nothing
/// to the organization's accounts for the deletion to take down.
///
/// The two rows are the two arms of that rule: a deployment deleted before it was ever
/// started, and one deleted after it ran. Both leave the deployment out of the list.
#[tokio::test]
async fn a_delete_reports_whether_the_deployment_ever_ran() {
    let harness = Harness::new();
    let tenant = harness.create_tenant("the tenant", "example-product").await;
    let tenant_id = tenant["TenantId"].as_str().unwrap_or_default().to_string();
    harness
        .poll_until(
            "the tenant",
            &format!("/providertenants/{tenant_id}"),
            "TenantStatus",
            "PROVIDER_PROVISIONING_COMPLETED",
        )
        .await;

    for (case, start_it, expected) in [
        ("never started", false, "DELETED"),
        ("started before", true, "DELETING"),
    ] {
        let created = harness
            .expect(
                case,
                201,
                "POST",
                "/providerdeployments",
                Some(json!({
                    "TenantId": tenant_id,
                    "CapabilityId": "EXAMPLE_CAPABILITY",
                    "DeploymentTargets": {
                        "TargetType": "ALL_ACCOUNTS",
                        "OrganizationalUnitIds": ["r-exam"],
                    },
                    "TargetRegions": [REGION],
                    "InvokerRoleArn": format!("arn:aws:iam::{ACCOUNT_ID}:role/invoker"),
                })),
            )
            .await;
        let deployment_id = created["DeploymentId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let path = format!("/providerdeployments/{deployment_id}");
        // A deployment can only be deleted once its capability provisioning is no longer
        // running, so both rows wait for the status that admits the call.
        harness
            .poll_until(case, &path, "DeploymentStatus", "PENDING_DEPLOYMENT")
            .await;
        if start_it {
            harness
                .expect(case, 202, "POST", &format!("{path}/start"), None)
                .await;
            harness
                .poll_until(case, &path, "DeploymentStatus", "DEPLOYED")
                .await;
        }

        let deleted = harness.expect(case, 202, "DELETE", &path, None).await;
        assert_eq!(
            deleted["DeploymentStatus"], expected,
            "case {case:?}: expected {expected}, got {deleted}"
        );
        assert_eq!(
            deleted["DeploymentId"].as_str().unwrap_or_default(),
            deployment_id,
            "case {case:?}: the delete answers the deployment it addressed, got {deleted}"
        );
        // Either way the deployment ends up deleted and out of the list.
        harness
            .poll_until(case, &path, "DeploymentStatus", "DELETED")
            .await;
        let listed = harness
            .expect(case, 200, "GET", "/providerdeployments", None)
            .await;
        let still_listed = listed["ProviderDeployments"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item["DeploymentId"].as_str() == Some(deployment_id.as_str()))
                    .count()
            })
            .unwrap_or_default();
        assert_eq!(
            still_listed, 0,
            "case {case:?}: a deleted deployment is not listed, got {listed}"
        );
    }
}

/// RULE: the status a provider reports for a provisioning request moves the resource that
/// request was sent for, and only when it follows the status that provider last reported; a
/// request Security Hub has nothing open for is ignored and answered successfully.
///
/// The rows span what the rule generalises over: each status of the published sequence, a
/// status out of that sequence, a stale request id (one a re-provisioning replaced), an id no
/// request of this account carries, and an account id that is not the one the request was sent
/// for.
#[tokio::test]
async fn a_provider_answers_the_provisioning_request_it_was_sent() {
    let harness = Harness::new();
    let tenant = harness.create_tenant("the tenant", "example-product").await;
    let tenant_id = tenant["TenantId"].as_str().unwrap_or_default().to_string();
    let path = format!("/providertenants/{tenant_id}");
    let first_request = harness.tenant_provisioning_message_id(&tenant_id);

    // The provider answers: it has the request, then it fails to provision the tenant. A
    // failed status is one no clock of this plane produces, so the tenant reading it is the
    // provider's own word.
    for (case, status, failed_reason) in [
        ("acknowledged", "ACKNOWLEDGED", None),
        ("in progress", "IN_PROGRESS", None),
        (
            "failed",
            "FAILED",
            Some("the provider rejected the sign-up"),
        ),
    ] {
        let mut body = json!({
            "CustomerAccountId": ACCOUNT_ID,
            "ProvisioningStatus": status,
        });
        if let Some(reason) = failed_reason {
            body["FailedReason"] = json!(reason);
        }
        let answered = harness
            .expect(
                case,
                200,
                "POST",
                &format!("/providerparameters/{first_request}"),
                Some(body),
            )
            .await;
        assert_eq!(
            answered["MessageId"].as_str().unwrap_or_default(),
            first_request,
            "case {case:?}: the answer names the provisioning request it reported on, got \
             {answered}"
        );
    }
    let failed = harness.expect("failed", 200, "GET", &path, None).await;
    assert_eq!(
        failed["TenantStatus"], "PROVIDER_PROVISIONING_FAILED",
        "case \"failed\": the provider's failure is what the tenant reports, got {failed}"
    );
    assert_eq!(
        failed["TenantStatusReason"], "the provider rejected the sign-up",
        "case \"failed\": the reason the provider sent is what describes it, got {failed}"
    );

    // "COMPLETED and FAILED are final, and you can't change one to the other": a later
    // completion of the same request is ignored and the tenant stays as it was.
    harness
        .expect(
            "a final status changed",
            200,
            "POST",
            &format!("/providerparameters/{first_request}"),
            Some(json!({
                "CustomerAccountId": ACCOUNT_ID,
                "ProvisioningStatus": "COMPLETED",
            })),
        )
        .await;
    let unchanged = harness
        .expect("a final status changed", 200, "GET", &path, None)
        .await;
    assert_eq!(
        unchanged["TenantStatus"], "PROVIDER_PROVISIONING_FAILED",
        "case \"a final status changed\": a status that does not follow the last one is \
         ignored, got {unchanged}"
    );

    // Updating a failed tenant asks the provider to provision it again, which is a NEW
    // provisioning request: the stale one no longer moves anything.
    let updated = harness
        .expect("a re-provisioning", 200, "PATCH", &path, Some(json!({})))
        .await;
    assert_eq!(
        updated["TenantStatus"], "PROVIDER_PROVISIONING_IN_PROGRESS",
        "case \"a re-provisioning\": the update asks the provider again, got {updated}"
    );
    let second_request = harness.tenant_provisioning_message_id(&tenant_id);
    assert_ne!(
        second_request, first_request,
        "case \"a re-provisioning\": the second round is its own provisioning request"
    );
    harness
        .expect(
            "a stale request",
            200,
            "POST",
            &format!("/providerparameters/{first_request}"),
            Some(json!({
                "CustomerAccountId": ACCOUNT_ID,
                "ProvisioningStatus": "ACKNOWLEDGED",
            })),
        )
        .await;

    // The provider answers the new request, and the tenant becomes ready on its word.
    for status in ["ACKNOWLEDGED", "COMPLETED"] {
        harness
            .expect(
                "the second round",
                200,
                "POST",
                &format!("/providerparameters/{second_request}"),
                Some(json!({
                    "CustomerAccountId": ACCOUNT_ID,
                    "ProvisioningStatus": status,
                    "ProviderParameters": [{ "Key": "ExternalId", "Value": "example-external" }],
                })),
            )
            .await;
    }
    let ready = harness.expect("the second round", 200, "GET", &path, None).await;
    assert_eq!(
        ready["TenantStatus"], "PROVIDER_PROVISIONING_COMPLETED",
        "case \"the second round\": the provider completed the provisioning, got {ready}"
    );
    assert!(
        ready["TenantStatusReason"].is_null(),
        "case \"the second round\": a tenant that is not failed carries no reason, got {ready}"
    );

    // An id no provisioning request of this account carries is ignored rather than refused:
    // this operation models no not-found shape.
    let ignored = harness
        .expect(
            "an unknown request",
            200,
            "POST",
            "/providerparameters/00000000-0000-0000-0000-000000000000",
            Some(json!({
                "CustomerAccountId": ACCOUNT_ID,
                "ProvisioningStatus": "ACKNOWLEDGED",
            })),
        )
        .await;
    assert!(
        ignored["Error"].is_null(),
        "case \"an unknown request\": an ignored request names no Error, got {ignored}"
    );

    // "The value must match the account in the provisioning request."
    let refused = harness
        .expect(
            "another account",
            400,
            "POST",
            &format!("/providerparameters/{second_request}"),
            Some(json!({
                "CustomerAccountId": "111122223333",
                "ProvisioningStatus": "IN_PROGRESS",
            })),
        )
        .await;
    assert_eq!(
        refused_code(&refused),
        "ValidationException",
        "case \"another account\": expected the client-input error this operation models, got \
         {refused}"
    );
    // A reason beside a status that is not the failed one contradicts it.
    let contradicted = harness
        .expect(
            "a reason without a failure",
            400,
            "POST",
            &format!("/providerparameters/{second_request}"),
            Some(json!({
                "CustomerAccountId": ACCOUNT_ID,
                "ProvisioningStatus": "IN_PROGRESS",
                "FailedReason": "nothing failed",
            })),
        )
        .await;
    assert_eq!(
        refused_code(&contradicted),
        "ValidationException",
        "case \"a reason without a failure\": expected the client-input error this operation \
         models, got {contradicted}"
    );
}

/// RULE: a list reports the resources the creates made, oldest first, bounded by `MaxResults`
/// with a token that resumes exactly where the previous page stopped and that no other list
/// can read.
///
/// The rows span the page size against the number of resources (a page smaller than the set,
/// one the size of it, one larger) and the filter each list declares.
#[tokio::test]
async fn a_list_pages_what_the_creates_made() {
    let harness = Harness::new();
    let mut tenant_ids: Vec<String> = Vec::new();
    for index in 0..3 {
        let created = harness
            .create_tenant(
                &format!("tenant {index}"),
                &format!("example-product-{index}"),
            )
            .await;
        tenant_ids.push(created["TenantId"].as_str().unwrap_or_default().to_string());
    }

    for (case, page_size, expected_pages) in [
        ("a page smaller than the set", 2, vec![2, 1]),
        ("a page the size of the set", 3, vec![3]),
        ("a page larger than the set", 100, vec![3]),
    ] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages: Vec<usize> = Vec::new();
        loop {
            let path = match token.as_deref() {
                Some(next) => format!("/providertenants?MaxResults={page_size}&NextToken={next}"),
                None => format!("/providertenants?MaxResults={page_size}"),
            };
            let page = harness.expect(case, 200, "GET", &path, None).await;
            let items = page["ProviderTenants"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a list answers its items, got {page}"))
                .clone();
            pages.push(items.len());
            for item in &items {
                seen.push(item["TenantId"].as_str().unwrap_or_default().to_string());
            }
            match page["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: expected the pages {expected_pages:?}, got {pages:?}"
        );
        assert_eq!(
            seen, tenant_ids,
            "case {case:?}: the pages together are the creates, oldest first"
        );
    }

    // `ProductId` selects a subset of that same order.
    let filtered = harness
        .expect(
            "one product",
            200,
            "GET",
            "/providertenants?ProductId=example-product-1",
            None,
        )
        .await;
    let ids: Vec<&str> = filtered["ProviderTenants"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["TenantId"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![tenant_ids[1].as_str()],
        "case \"one product\": expected only that product's tenant, got {filtered}"
    );

    // A token this list did not mint is not an offset.
    for invalid in ["not-a-token", "00", "ffffffff"] {
        let refused = harness
            .expect(
                invalid,
                400,
                "GET",
                &format!("/providertenants?NextToken={invalid}"),
                None,
            )
            .await;
        assert_eq!(
            refused["Message"].as_str().unwrap_or_default(),
            "NextToken is not a token this operation issued",
            "case {invalid:?}: expected the refusal of a token this list never issued, got \
             {refused}"
        );
    }

    // The deployment list reads its own token and no other list's.
    let tenant_page = harness
        .expect("one tenant page", 200, "GET", "/providertenants?MaxResults=1", None)
        .await;
    let tenant_token = tenant_page["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a bounded page answers a token, got {tenant_page}"));
    let refused = harness
        .expect(
            "a token from another list",
            400,
            "GET",
            &format!("/providerdeployments?NextToken={tenant_token}"),
            None,
        )
        .await;
    assert_eq!(
        refused["Message"].as_str().unwrap_or_default(),
        "NextToken is not a token this operation issued",
        "case \"a token from another list\": a token minted for the tenants is not one the \
         deployments issued, got {refused}"
    );

    // The span itself is what the plane counts a transition in; the poll above is what waits
    // for one, so nothing here asserts on elapsed time.
    assert!(
        SPAN >= Duration::from_secs(1),
        "the span is never zero, so a caller acting straight after a call still sees the \
         transient status"
    );
}
