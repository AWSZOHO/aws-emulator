// SPDX-License-Identifier: CC0-1.0

//! The FORM of the ARN this service mints for its entities.
//!
//! RULE under test: an entity ARN of this service is
//! `arn:<partition>:network-security-manager:<region>:<account>:<entity-type>:<entityId>` —
//! the lowercase singular entity type and the service-generated id joined by a COLON, with a
//! further `:<version>` appended when a published version is pinned. The model's own
//! `@examples` fix that resource field for every entity of this service
//! (`smithy_query(query="operation", operation="CreateDeployment")` — `deploymentArn`
//! "arn:aws:network-security-manager:us-east-1:123456789012:deployment:def456" with
//! `associatedPolicyList` "...:policy:xyz789" and `associatedScopeList` "...:scope:abc123",
//! and `AssociatedPolicy.policyArn` documented "...:policy:abc123:3"), so the rule belongs to
//! the ENTITY rather than to one operation: every create mints it that way.
//!
//! The rows span every entity this service mints an ARN for — the values of
//! `ServiceResourceType` (`smithy_query(query="shape", shape="ServiceResourceType")`): Rule,
//! Template, Policy, Deployment and Scope — and each is asserted the way a client reads an
//! ARN: splitting the resource field on `:` to recover the entity type and the id, and
//! handing the whole ARN back as that entity's identifier.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a client sees.

use std::sync::Arc;

use service_com_amazonaws_networksecuritymanager_piccolocustomerapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the request's credential scope names, and so the region every minted ARN
/// carries.
const REGION: &str = "us-east-1";

/// What a caller sees: the HTTP facts it branches on plus the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    json: serde_json::Value,
}

impl Reply {
    fn string_at(&self, member: &str) -> String {
        self.json[member]
            .as_str()
            .unwrap_or_else(|| panic!("{member} is required, got {:?}", self.json))
            .to_string()
    }
}

/// The emulator under test: this one service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The wire behaviour under test is the operations', not SigV4's.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "network-security-manager.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            // The credential scope is what routes the request to this service and names the
            // region its ARNs carry.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/us-east-1/\
                 network-security-manager/aws4_request, SignedHeaders=host, Signature=0",
            )
            .body(payload)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let json = if raw.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null)
        };
        Reply { status, json }
    }

    /// Create one entity, asserting the create itself succeeded.
    async fn create(&self, collection: &str, label: &str, body: serde_json::Value) -> Reply {
        let reply = self.call("POST", &format!("/{collection}"), Some(body)).await;
        assert_eq!(
            reply.status, 201,
            "case {label}: creating in /{collection} expected 201, got {} {:?}",
            reply.status, reply.json
        );
        reply
    }

    /// Read one entity back by the identifier a client sends, percent-encoded the way an AWS
    /// SDK carries an ARN in a non-greedy `@httpLabel`.
    async fn read(&self, collection: &str, identifier: &str) -> Reply {
        let encoded = identifier.replace(':', "%3A").replace('/', "%2F");
        self.call("GET", &format!("/{collection}/{encoded}"), None)
            .await
    }
}

/// One entity's minted identity: what the create answered, and where it is read back.
struct Minted {
    /// The `ServiceResourceType` of the entity.
    resource_type: &'static str,
    /// The collection its reads hang off.
    collection: &'static str,
    arn: String,
    id: String,
}

/// Create one of every entity this service mints an ARN for, in dependency order: the
/// template groups the rule, the deployment applies the policy to the scope.
async fn mint_every_entity(emulator: &Emulator) -> Vec<Minted> {
    let rule = emulator
        .create(
            "rules",
            "the rule",
            serde_json::json!({
                "ruleName": "arn-form-rule",
                "firewallType": "WAF",
                "ruleType": "CONFIGURATION",
                "configuration": { "DefaultAction": "ALLOW" },
            }),
        )
        .await;
    let template = emulator
        .create(
            "templates",
            "the template",
            serde_json::json!({
                "templateName": "arn-form-template",
                "firewallType": "WAF",
                "associatedRuleList": [{ "ruleIdentifier": rule.string_at("ruleArn") }],
            }),
        )
        .await;
    let policy = emulator
        .create(
            "policies",
            "the policy",
            serde_json::json!({
                "policyName": "arn-form-policy",
                "priority": 1,
                // The firewall type whose policies carry no associations, so one create is
                // all this row needs.
                "firewallType": "SHIELD_ADVANCED",
                "policyConfiguration": {
                    "remediationEnabled": true,
                    "resourcesCleanUp": true,
                },
            }),
        )
        .await;
    let scope = emulator
        .create(
            "scopes",
            "the scope",
            serde_json::json!({
                "scopeName": "arn-form-scope",
                "scopeConfiguration": {
                    "resourceScopes": { "AWS::EC2::EIP": { "includeAll": true } },
                },
            }),
        )
        .await;
    let deployment = emulator
        .create(
            "deployments",
            "the deployment",
            serde_json::json!({
                "deploymentName": "arn-form-deployment",
                "deploymentConfiguration": { "enableCrossAccountVisibility": false },
                "associatedPolicyList": [{ "policyIdentifier": policy.string_at("policyArn") }],
                "associatedScopeList": [{ "scopeIdentifier": scope.string_at("scopeArn") }],
            }),
        )
        .await;

    vec![
        Minted {
            resource_type: "Rule",
            collection: "rules",
            arn: rule.string_at("ruleArn"),
            id: rule.string_at("ruleId"),
        },
        Minted {
            resource_type: "Template",
            collection: "templates",
            arn: template.string_at("templateArn"),
            id: template.string_at("templateId"),
        },
        Minted {
            resource_type: "Policy",
            collection: "policies",
            arn: policy.string_at("policyArn"),
            id: policy.string_at("policyId"),
        },
        Minted {
            resource_type: "Deployment",
            collection: "deployments",
            arn: deployment.string_at("deploymentArn"),
            id: deployment.string_at("deploymentId"),
        },
        Minted {
            resource_type: "Scope",
            collection: "scopes",
            arn: scope.string_at("scopeArn"),
            id: scope.string_at("scopeId"),
        },
    ]
}

/// RULE: every entity's create mints the colon-delimited resource field, so a client that
/// splits it recovers the entity type and the id — and the ARN resolves back to the entity it
/// names.
#[tokio::test]
async fn every_entity_arn_joins_its_type_and_id_with_a_colon() {
    let emulator = Emulator::new();

    for minted in mint_every_entity(&emulator).await {
        let case = minted.resource_type;
        // The ARN the service must mint, built from the same helper the handlers use rather
        // than from a hardcoded literal.
        let expected = engine::emulator_arn(
            "network-security-manager",
            REGION,
            &format!("{}:{}", case.to_lowercase(), minted.id),
        );
        assert_eq!(
            minted.arn, expected,
            "case {case:?}: expected the ARN {expected:?}, got {:?}",
            minted.arn
        );

        // What a client does with the ARN: five colons separate the six ARN fields, and the
        // resource field's own colon separates the entity type from the id.
        let resource_field = minted
            .arn
            .splitn(6, ':')
            .nth(5)
            .unwrap_or_else(|| panic!("case {case:?}: no resource field in {:?}", minted.arn));
        let parsed: Vec<&str> = resource_field.split(':').collect();
        assert_eq!(
            parsed,
            vec![case.to_lowercase().as_str(), minted.id.as_str()],
            "case {case:?}: expected the resource field to split into the entity type and the \
             id, got {parsed:?}"
        );

        // Appending a version qualifier leaves the type and the id where they were, which is
        // what lets a client pin a published version.
        let pinned = format!("{}:3", minted.arn);
        assert_eq!(
            pinned.splitn(6, ':').nth(5).map(|field| field
                .split(':')
                .collect::<Vec<_>>()),
            Some(vec![case.to_lowercase().as_str(), minted.id.as_str(), "3"]),
            "case {case:?}: a version-qualified ARN must keep its type and id, got {pinned:?}"
        );

        // The ARN is the entity's identifier: it reads back the entity it names.
        let read = emulator.read(minted.collection, &minted.arn).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: reading {:?} back expected 200, got {} {:?}",
            minted.arn, read.status, read.json
        );
        let id_member = format!("{}Id", case.to_lowercase());
        assert_eq!(
            read.string_at(&id_member),
            minted.id,
            "case {case:?}: the read must answer the id the create minted"
        );
    }
}
