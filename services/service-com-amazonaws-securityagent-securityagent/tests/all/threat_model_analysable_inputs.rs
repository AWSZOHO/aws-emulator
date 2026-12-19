// SPDX-License-Identifier: CC0-1.0

//! WHICH inputs a threat model configuration must name, and the sentence the service
//! refuses one that names none with, end to end over the wire through the real router
//! (`crate::support`).
//!
//! The rule this suite owns: a threat model is analysed over the documents and the code it
//! is pointed at, so `CreateThreatModel` stores a configuration naming at least one of
//! `scopeDocs`, `assets.sourceCode` or `assets.integratedRepositories`, and refuses every
//! other configuration — including one naming only asset lists the analysis does not read
//! — with HTTP 400 `ValidationException` and one fixed sentence that states exactly those
//! three paths.
//!
//! The rows span the class: EVERY member of `Assets` alone, the scoped documents alone,
//! each analysable path beside a non-analysable one, the empty lists, and the member left
//! out altogether.

use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::THREAT_MODEL_INPUTS_REQUIRED;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, member, ok, threat_model_title};

/// The IAM role the agent space of this suite associates with itself, and so the role a
/// threat model created in it may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The sentence the service refuses a configuration naming nothing to analyse with,
/// written out here rather than taken from the crate: it is the wording a client reads, so
/// a case must fail when the constant behind it changes.
const INPUTS_REQUIRED: &str = "At least one of scopeDocs, assets.sourceCode, or \
                               assets.integratedRepositories must be provided";

/// One entry for each list of `Assets`, in the form that shape's member declares
/// (`smithy_query(query="shape",shape="Assets,Endpoint,Actor,DocumentInfo,\
/// SourceCodeRepository,IntegratedRepository,TrustedCaCertificate,ClientCertificate",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/\
/// com-amazonaws-securityagent-securityagent.json")`).
fn asset_entry(list: &str) -> Value {
    match list {
        "endpoints" => json!({"uri": "https://alpha.example.com/api"}),
        "actors" => json!({"identifier": "service-user"}),
        "documents" => json!({"s3Location": "s3://sec-agent/design.pdf"}),
        "sourceCode" => json!({"s3Location": "s3://sec-agent/service.zip"}),
        "integratedRepositories" => {
            json!({"integrationId": "int-1", "providerResourceId": "repo-42"})
        }
        "trustedCaCertificates" => json!({"source": {"s3Location": "s3://sec-agent/ca.pem"}}),
        "clientCertificates" => json!({
            "name": "mtls-alpha",
            "secretArn": "arn:aws:secretsmanager:us-east-1:000000000000:secret:mtls",
            "origins": ["https://alpha.example.com"],
        }),
        other => panic!("no entry form is known for the asset list {other:?}"),
    }
}

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn seed_space(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        "seed",
    )
    .await;
    member(&created, "agentSpaceId").expect("CreateAgentSpace returns an agentSpaceId")
}

/// RULE: the three request paths that satisfy the input rule are `scopeDocs`,
/// `assets.sourceCode` and `assets.integratedRepositories`; a configuration naming at least
/// one of them is stored, and one naming none of them is refused with HTTP 400
/// `ValidationException` and the service's fixed sentence, whichever other members it
/// carries.
#[tokio::test]
async fn only_the_inputs_the_analysis_reads_satisfy_the_rule() {
    let router = crate::support::emulator();
    let agent_space_id = seed_space(&router, "threat-model-inputs").await;

    // The rows differ along which list the configuration names, how many it names, whether
    // the lists are empty, and whether the member is there at all.
    let one = |list: &str| json!({list: [asset_entry(list)]});
    let scope_doc = json!([{"s3Location": "s3://sec-agent/scope.md"}]);
    let rows: Vec<(&str, Value, bool)> = vec![
        // Each list of the asset bag ALONE: only the two the analysis reads satisfy it.
        ("endpoints alone", json!({"assets": one("endpoints")}), false),
        ("actors alone", json!({"assets": one("actors")}), false),
        ("documents alone", json!({"assets": one("documents")}), false),
        (
            "trustedCaCertificates alone",
            json!({"assets": one("trustedCaCertificates")}),
            false,
        ),
        (
            "clientCertificates alone",
            json!({"assets": one("clientCertificates")}),
            false,
        ),
        (
            "every list the analysis does not read at once",
            json!({"assets": {
                "endpoints": [asset_entry("endpoints")],
                "actors": [asset_entry("actors")],
                "documents": [asset_entry("documents")],
                "trustedCaCertificates": [asset_entry("trustedCaCertificates")],
                "clientCertificates": [asset_entry("clientCertificates")],
            }}),
            false,
        ),
        (
            "sourceCode alone",
            json!({"assets": one("sourceCode")}),
            true,
        ),
        (
            "integratedRepositories alone",
            json!({"assets": one("integratedRepositories")}),
            true,
        ),
        // The scoped documents, with no asset bag at all and beside an empty one.
        (
            "scopeDocs alone, with no assets member",
            json!({"scopeDocs": scope_doc}),
            true,
        ),
        (
            "scopeDocs beside an empty asset bag",
            json!({"assets": {}, "scopeDocs": scope_doc}),
            true,
        ),
        (
            "scopeDocs beside a list the analysis does not read",
            json!({"assets": one("endpoints"), "scopeDocs": scope_doc}),
            true,
        ),
        // An analysable path beside a non-analysable one still satisfies the rule.
        (
            "sourceCode beside endpoints and actors",
            json!({"assets": {
                "endpoints": [asset_entry("endpoints")],
                "actors": [asset_entry("actors")],
                "sourceCode": [asset_entry("sourceCode")],
            }}),
            true,
        ),
        (
            "integratedRepositories beside documents",
            json!({"assets": {
                "documents": [asset_entry("documents")],
                "integratedRepositories": [asset_entry("integratedRepositories")],
            }}),
            true,
        ),
        // Nothing named at all: absent, empty, and empty under every name.
        (
            "no assets and no scopeDocs member at all",
            json!({}),
            false,
        ),
        (
            "an empty asset bag and empty scopeDocs",
            json!({"assets": {}, "scopeDocs": []}),
            false,
        ),
        (
            "the analysable lists present but empty",
            json!({"assets": {"sourceCode": [], "integratedRepositories": []}, "scopeDocs": []}),
            false,
        ),
        (
            "an empty analysable list beside a non-analysable one",
            json!({"assets": {"sourceCode": [], "endpoints": [asset_entry("endpoints")]}}),
            false,
        ),
    ];

    for (case, extras, accepted) in rows {
        let mut request = extras;
        request["agentSpaceId"] = json!(agent_space_id);
        request["title"] = json!(threat_model_title(&format!("inputs {case}")));
        request["serviceRole"] = json!(LISTED_ROLE);

        let answer = call(&router, "CreateThreatModel", &request).await;
        if accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the configuration to be stored, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            // Stored, not merely answered: the read of the minted id reports the record.
            let id = member(&answer.body, "threatModelId")
                .unwrap_or_else(|| panic!("case {case:?}: the create returned no id"));
            let payload = ok(
                &router,
                "BatchGetThreatModels",
                &json!({"agentSpaceId": agent_space_id, "threatModelIds": [id]}),
                case,
            )
            .await;
            let records = payload
                .get("threatModels")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: expected threatModels, got {payload}"));
            assert_eq!(
                records.len(),
                1,
                "case {case:?}: expected the threat model to read back, got {payload}"
            );
            continue;
        }

        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected a 400 for a configuration naming nothing to analyse, \
             got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {case:?}: expected the ValidationException error code, got {:?} with {}",
            answer.error_code, answer.body
        );
        let message = member(&answer.body, "message").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refusal carries no message: {}",
                answer.body
            )
        });
        // ONE fixed sentence, whichever members the request left out: it states the three
        // accepted paths and carries nothing the caller sent.
        assert_eq!(
            message, INPUTS_REQUIRED,
            "case {case:?}: expected the service's sentence {INPUTS_REQUIRED:?}, got \
             {message:?}"
        );
        for sent in [
            agent_space_id.as_str(),
            "inputs ",
            LISTED_ROLE,
            "tm-",
            "endpoints",
            "actors",
        ] {
            assert!(
                !message.contains(sent),
                "case {case:?}: expected a sentence carrying nothing of the request, got \
                 {message:?} carrying {sent:?}"
            );
        }
        // A rule of the service rather than a modelled member constraint, so no fieldList.
        assert!(
            answer.body.get("fieldList").is_none(),
            "case {case:?}: expected no fieldList on a rule refusal, got {}",
            answer.body
        );
    }

    // The sentence the crate states IS the sentence the wire carries.
    assert_eq!(
        THREAT_MODEL_INPUTS_REQUIRED, INPUTS_REQUIRED,
        "expected the service's constant to state {INPUTS_REQUIRED:?}, got \
         {THREAT_MODEL_INPUTS_REQUIRED:?}"
    );
}
