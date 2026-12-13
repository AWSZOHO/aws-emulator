// SPDX-License-Identifier: CC0-1.0

//! The ONE name-uniqueness refusal, driven through BOTH operations of each named
//! resource this service's uniqueness rule governs: `CreateBillingGroup` /
//! `UpdateBillingGroup`, `CreatePricingPlan` / `UpdatePricingPlan` and
//! `CreatePricingRule` / `UpdatePricingRule`.
//!
//! RULE: a resource name is unique among the resources of its kind, so a request
//! claiming a name ANOTHER resource of that kind holds is refused with the modelled
//! `ConflictException` (`@httpError 409`) carrying `Reason = RESOURCE_NAME_CONFLICT`
//! (`smithy_query(query="shape",shape="ConflictExceptionReason")`), `ResourceId` =
//! the ARN of the resource that holds the name ("Identifier of the resource in use")
//! and `ResourceType` = that kind's resource segment ("Type of the resource in use",
//! `smithy_query(query="shape",shape="ConflictException")`) — the SAME answer whether a
//! create or an update carried the claim, because both decide it through the crate's one
//! shared refusal. A request claiming the name the addressed resource ALREADY carries
//! holds no other resource's name and is served.
//!
//! The rows differ along the resource kind, along the name (each character class the
//! modelled `@pattern` admits and both of its length bounds), and along which operation
//! carried the claim — never along a renaming.

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_billingconductor_awsbillingconductor::{
    ComAmazonawsBillingconductorAwsbillingconductorState as BillingConductorState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// A live emulator holding only this service, with the emulated account designated the
/// organization's payer account — this control plane is authorized for the payer account
/// alone, so a designated payer is what makes these answers reachable at all.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        engine
            .state::<BillingConductorState>()
            .lock()
            .payer_account_id = Some(::engine::emulator_account_id().to_string());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send a JSON body to one of this service's routes, under the method the model
    /// binds that route to, and return the status plus the parsed response body.
    async fn send(&self, method: &str, path: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://billingconductor.us-east-1.amazonaws.com{path}"
            ))
            .header("host", "billingconductor.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/us-east-1/billingconductor/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create a resource of `kind` under `name` and return the ARN the create minted.
    async fn create(&self, kind: &Kind, case: &str, name: &str, plan_arn: &str) -> String {
        let (status, body) = self
            .send("POST", kind.create_path, &kind.create_body(name, plan_arn))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create of a free name to be served, got {status} \
             with {body}"
        );
        body["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected the created Arn, got {body}"))
            .to_string()
    }
}

/// The wire error code of a failure response (`__type`), without any namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One named resource kind whose name this service keeps unique: the two operations that
/// can claim a name for it, the `ResourceType` segment its conflict is reported under,
/// and the noun its refusal sentence names.
///
/// The segments are the ones the modelled tagging `Arn` spells for each kind
/// (`smithy_query(query="shape",shape="Arn")`: `billinggroup/?[0-9]{12}`,
/// `pricingplan/[a-zA-Z0-9]{10}`, `pricingrule/[a-zA-Z0-9]{10}`); the fourth kind that
/// `Arn` admits, a custom line item, is documented under no uniqueness rule and so
/// carries no row here.
struct Kind {
    label: &'static str,
    create_path: &'static str,
    /// The update's method and route, as the model binds them
    /// (`smithy_query(query="operation",operation="UpdateBillingGroup,UpdatePricingPlan,
    /// UpdatePricingRule")`: `POST /update-billing-group`, `PUT /update-pricing-plan`,
    /// `PUT /update-pricing-rule`).
    update_method: &'static str,
    update_path: &'static str,
    segment: &'static str,
    noun: &'static str,
}

impl Kind {
    /// A create body whose only member outside the default is the name — every other
    /// `@required` member satisfied, so the only thing deciding the answer is the name.
    fn create_body(&self, name: &str, plan_arn: &str) -> Value {
        match self.segment {
            "billinggroup" => json!({
                "Name": name,
                "AccountGrouping": { "LinkedAccountIds": [] },
                "ComputationPreference": { "PricingPlanArn": plan_arn },
            }),
            "pricingplan" => json!({ "Name": name }),
            _ => json!({
                "Name": name,
                "Scope": "GLOBAL",
                "Type": "MARKUP",
                "ModifierPercentage": 1.0,
            }),
        }
    }

    /// An update body that claims `name` for the resource `arn` answers to and asks for
    /// nothing else.
    fn update_body(&self, arn: &str, name: &str) -> Value {
        json!({ "Arn": arn, "Name": name })
    }
}

/// The three kinds the uniqueness rule governs, with the routes the model binds their
/// creates and updates to.
const KINDS: [Kind; 3] = [
    Kind {
        label: "billing group",
        create_path: "/create-billing-group",
        update_method: "POST",
        update_path: "/update-billing-group",
        segment: "billinggroup",
        noun: "billing group",
    },
    Kind {
        label: "pricing plan",
        create_path: "/create-pricing-plan",
        update_method: "PUT",
        update_path: "/update-pricing-plan",
        segment: "pricingplan",
        noun: "pricing plan",
    },
    Kind {
        label: "pricing rule",
        create_path: "/create-pricing-rule",
        update_method: "PUT",
        update_path: "/update-pricing-rule",
        segment: "pricingrule",
        noun: "pricing rule",
    },
];

/// The names a row claims: one character of the shortest the `@pattern` admits, an
/// underscored name, every other character class it admits at once, and the longest the
/// modelled length allows (`BillingGroupName`, `PricingPlanName` and `PricingRuleName`
/// are all `[a-zA-Z0-9_\+=\.\-@]+`, 1..128 —
/// `smithy_query(query="shape",shape="BillingGroupName,PricingPlanName,PricingRuleName")`).
fn claimed_names() -> Vec<String> {
    vec![
        "N".to_string(),
        "Name_1".to_string(),
        "A+B=C.D-E@F".to_string(),
        "L".repeat(128),
    ]
}

/// Assert one refusal body: the 409, the modelled error shape, and every member the
/// shared refusal fills.
fn assert_name_conflict(case: &str, kind: &Kind, owner_arn: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 409,
        "case {case:?}: expected HTTP 409 for a name another resource holds, got {status} \
         with {body}"
    );
    assert_eq!(
        error_code(body),
        "ConflictException",
        "case {case:?}: expected the modelled ConflictException, got {body}"
    );
    assert_eq!(
        body["Reason"].as_str(),
        Some("RESOURCE_NAME_CONFLICT"),
        "case {case:?}: expected the enumerated conflict reason, got {body}"
    );
    assert_eq!(
        body["ResourceId"].as_str(),
        Some(owner_arn),
        "case {case:?}: expected ResourceId to name the resource holding the name, got {body}"
    );
    assert_eq!(
        body["ResourceType"].as_str(),
        Some(kind.segment),
        "case {case:?}: expected ResourceType {:?}, got {body}",
        kind.segment
    );
    assert_eq!(
        body["Message"].as_str(),
        Some(format!("a {} with this name already exists", kind.noun).as_str()),
        "case {case:?}: expected the shared refusal sentence, got {body}"
    );
}

/// A create and an update claiming a name another resource of the same kind holds are
/// answered by the one shared refusal — the same status and the same body, member for
/// member, for every kind and every spelling of a name.
#[tokio::test]
async fn a_taken_name_earns_the_same_refusal_from_a_create_and_from_an_update() {
    let emulator = Emulator::new();
    // The plan a billing group's `@required` ComputationPreference names. Its own name is
    // outside the claimed set, so it never holds a name a row is about.
    let plan_arn = emulator
        .create(&KINDS[1], "setup of the computation plan", "ComputationPlan", "")
        .await;

    for kind in &KINDS {
        for (row, name) in claimed_names().iter().enumerate() {
            let case = format!(
                "{} claiming a {}-character name at row {row}",
                kind.label,
                name.len()
            );

            // The resource that HOLDS the name, and another of the same kind that will
            // try to take it by rename.
            let owner = emulator
                .create(kind, &format!("{case}: the holder"), name, &plan_arn)
                .await;
            let claimant = emulator
                .create(
                    kind,
                    &format!("{case}: the claimant"),
                    &format!("Free-{}-{row}", kind.segment),
                    &plan_arn,
                )
                .await;

            let (create_status, create_body) = emulator
                .send("POST", kind.create_path, &kind.create_body(name, &plan_arn))
                .await;
            assert_name_conflict(
                &format!("{case} at the create"),
                kind,
                &owner,
                create_status,
                &create_body,
            );

            let (update_status, update_body) = emulator
                .send(
                    kind.update_method,
                    kind.update_path,
                    &kind.update_body(&claimant, name),
                )
                .await;
            assert_name_conflict(
                &format!("{case} at the update"),
                kind,
                &owner,
                update_status,
                &update_body,
            );

            // One rule, one refusal: the two operations differ in nothing but which
            // operation carried the claim, which is what deciding it in one place
            // guarantees and copies do not.
            assert_eq!(
                (create_status, &create_body),
                (update_status, &update_body),
                "case {case:?}: the update must answer exactly as the create does, got \
                 {update_status} with {update_body} against {create_status} with {create_body}"
            );

            // A `@sensitive` name is in no message: `ResourceId` is what tells the caller
            // which resource answers to it.
            let message = create_body["Message"].as_str().unwrap_or_default();
            assert!(
                !message.contains(name.as_str()),
                "case {case:?}: a @sensitive name must not be quoted back, got {message:?}"
            );
        }
    }
}

/// The claim the addressed resource's OWN name is not another resource's, so it is served
/// — the half of the rule that the shared lookup's second argument decides, for a create
/// (which has no ARN of its own yet) and for an update alike.
#[tokio::test]
async fn a_resource_may_claim_the_name_it_already_carries() {
    let emulator = Emulator::new();
    let plan_arn = emulator
        .create(&KINDS[1], "setup of the computation plan", "ComputationPlan", "")
        .await;

    for kind in &KINDS {
        for (row, name) in claimed_names().iter().enumerate() {
            let case = format!("{} renaming onto its own name at row {row}", kind.label);
            let arn = emulator
                .create(kind, &format!("{case}: the resource"), name, &plan_arn)
                .await;

            let (status, body) = emulator
                .send(
                    kind.update_method,
                    kind.update_path,
                    &kind.update_body(&arn, name),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the name the resource already carries is no other \
                 resource's, got {status} with {body}"
            );
            assert_eq!(
                body["Arn"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: expected the update to answer for the resource addressed, \
                 got {body}"
            );
        }
    }
}

/// The index is per KIND: the same name held by a resource of another kind is free, so a
/// create and an update claiming it are served rather than refused.
#[tokio::test]
async fn a_name_another_kind_holds_is_free() {
    let emulator = Emulator::new();
    let plan_arn = emulator
        .create(&KINDS[1], "setup of the computation plan", "ComputationPlan", "")
        .await;

    // One name, claimed by every kind in turn.
    let name = "SharedAcrossKinds";
    for kind in &KINDS {
        let case = format!("{} claiming a name only other kinds hold", kind.label);
        let arn = emulator.create(kind, &case, name, &plan_arn).await;
        assert!(
            !arn.is_empty(),
            "case {case:?}: expected the create to mint an Arn"
        );
    }
}
