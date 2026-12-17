// SPDX-License-Identifier: CC0-1.0

//! What a policy engine on its way OUT reports about the guardrail providers registered on it.
//!
//! Each test drives the service the way the router does: an `http::Request` through
//! `MultiServiceRouter::dispatch`, so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised against the one shared engine.
//! The harness and the reads come from the `policy_engine_deletion` suite, which already pins
//! what an accepted deletion reports about the engine itself, and the built-in provider's
//! descriptor is asserted by the one reading `list_projection_wire_form` owns.
//!
//! The rule under test, read off the Smithy model rather than off any one recorded response:
//! **a response that projects a policy engine through a shape declaring
//! `policyInformationProviderConfiguration` reports that member, and the map it reports always
//! carries the built-in provider beside every third-party provider the engine's own requests
//! registered — on every face of the engine and in every status it is in.** The member is
//! declared on `PolicyEngine`, the element `ListPolicyEngines` pages over, and on the create's,
//! the read's, the change's and the DELETE's response alike
//! (`smithy_query(query="operation",operation="DeletePolicyEngine,ListPolicyEngines")`), and it
//! is "the guardrail providers registered on this policy engine, keyed by provider ID,
//! including the built-in `BedrockGuardrails` provider"
//! (`smithy_query(query="doc",shape="PolicyEngine",
//! member="policyInformationProviderConfiguration")`) — a map a request may never key the
//! built-in provider into, since "Amazon Bedrock Guardrails (`BedrockGuardrails`) is a built-in
//! provider on every policy engine. You can't include it in this map"
//! (`smithy_query(query="doc",shape="CreatePolicyEngineRequest",
//! member="policyInformationProviderConfiguration")`). So the map belongs to the engine, not to
//! the operation that reports it: a face that drops it, or that reports it as a summary of
//! itself, leaves a client enumerating engines unable to see which provider checks a policy may
//! name.
//!
//! The faces the sibling suites pin are the create, the single read, the change and the
//! listing of a live engine (`list_projection_wire_form`, `policy_engine_listing`,
//! `policy_engine_page_projection_is_the_read`, `policy_engine_update_completes_in_the_call`).
//! What this suite pins is the retirement end of the same rule: the DELETE's own answer, and
//! the read and the `ListPolicyEngines` entry of an engine whose retirement is under way —
//! "this is an asynchronous operation. Use the GetPolicyEngine operation to poll the status
//! field to track completion", so an engine in `DELETING` is an engine a client still reads
//! and still lists.
//!
//! The rows differ along what the rule generalises over: how many third-party providers the
//! create registered and whether each was left to its documented default URL or given one,
//! and whether the deletion arrived while the engine was still `CREATING` or after the clock
//! had settled it `ACTIVE`.

use serde_json::{json, Value};

use crate::list_projection_wire_form::{api_key_credential_provider, assert_built_in_provider};
use crate::policy_engine_deletion::{
    create_policy_engine, delete_policy_engine, get_policy_engine, poll_policy_engine_until,
    router, send, text,
};

/// The Region these rows sign for, which is the one the shared harness signs for.
const REGION: &str = "us-east-1";

/// The provider ID the built-in guardrail provider is keyed by in the map every face of a
/// policy engine reports.
const BUILT_IN_PROVIDER: &str = "BedrockGuardrails";

/// The member whose projection these rows read.
const PROVIDER_MAP: &str = "policyInformationProviderConfiguration";

/// The status an engine carries while the deletion it accepted is still under way.
const STATUS_DELETING: &str = "DELETING";

/// One category per check of the built-in provider, read back from the FAR END of that check's
/// published catalogue.
///
/// Source: the catalogues in `src/state/policy_information_providers.rs` — Amazon Bedrock
/// Guardrails' own content-filter types, prompt-attack categories and sensitive-information
/// entity types. `list_projection_wire_form` reads one category per check from the middle of
/// each; these are entries no suite and no issue cited, so a projection that carried only the
/// leading entries of a catalogue fails these rows.
const CATEGORIES_AT_THE_FAR_END: [(&str, &str); 3] = [
    ("BedrockGuardrails::ContentFilter", "INSULTS"),
    ("BedrockGuardrails::PromptAttack", "JAILBREAK"),
    (
        "BedrockGuardrails::SensitiveInformation",
        "CA_SOCIAL_INSURANCE_NUMBER",
    ),
];

/// One third-party guardrail provider a create registers, with the URL every face then reports
/// the engine calls it at.
///
/// The defaults below are the model's own: "If you omit it, `CheckPoint`, `PromptSecurity`,
/// and `Zscaler` use their default URL… Netskope and Rubrik have no default URL, so you must
/// specify it" (`smithy_query(query="doc",
/// shape="CreatePolicyInformationProviderConfiguration",member="url")`), which states each
/// default — so this table is that sentence and not a choice of this suite's.
struct Provider {
    /// A `PolicyInformationProviderTemplateId` (`^[A-Za-z][A-Za-z0-9_]*$`).
    id: &'static str,
    /// The URL the create names; `None` leaves the provider to its documented default.
    named_url: Option<&'static str>,
    /// The URL every face reports for this provider once it is registered.
    expected_url: &'static str,
}

/// A URL for a provider the model gives no default for, so the create has to name one.
const NETSKOPE_URL: &str = "https://guardrails.netskope.example.com";

const CHECK_POINT: Provider = Provider {
    id: "CheckPoint",
    named_url: None,
    expected_url: "https://api.lakera.ai",
};
const ZSCALER: Provider = Provider {
    id: "Zscaler",
    named_url: None,
    expected_url: "https://api.zseclipse.net",
};
const PROMPT_SECURITY: Provider = Provider {
    id: "PromptSecurity",
    named_url: None,
    expected_url: "https://useast.prompt.security",
};
const NETSKOPE: Provider = Provider {
    id: "Netskope",
    named_url: Some(NETSKOPE_URL),
    expected_url: NETSKOPE_URL,
};

/// One row of the retirement table.
struct Row {
    case: &'static str,
    /// The engine's name (`PolicyEngineName` is `^[A-Za-z][A-Za-z0-9_]*$`, 1..48).
    name: &'static str,
    /// The third-party providers this engine's create registers.
    registered: &'static [Provider],
    /// Whether the clock has already settled the engine to `ACTIVE` before the deletion
    /// arrives; `false` deletes it while it is still `CREATING`.
    settled_before_delete: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an engine with nothing but the built-in provider, deleted while CREATING",
            name: "Retired_plain_engine",
            registered: &[],
            settled_before_delete: false,
        },
        Row {
            case: "an engine with nothing but the built-in provider, deleted once ACTIVE",
            name: "Retired_settled_engine",
            registered: &[],
            settled_before_delete: true,
        },
        Row {
            case: "one third-party provider left to its documented default URL, deleted while \
                   CREATING",
            name: "Retired_default_url_engine",
            registered: &[CHECK_POINT],
            settled_before_delete: false,
        },
        Row {
            case: "one third-party provider the model gives no default URL for, deleted once \
                   ACTIVE",
            name: "Retired_named_url_engine",
            registered: &[NETSKOPE],
            settled_before_delete: true,
        },
        Row {
            case: "two third-party providers, deleted while CREATING",
            name: "Retired_two_provider_engine",
            registered: &[CHECK_POINT, ZSCALER],
            settled_before_delete: false,
        },
        Row {
            case: "two third-party providers, one of them with a named URL, deleted once ACTIVE",
            name: "Retired_mixed_provider_engine",
            registered: &[PROMPT_SECURITY, NETSKOPE],
            settled_before_delete: true,
        },
    ]
}

impl Row {
    /// The `CreatePolicyEngine` body this row sends.
    fn body(&self) -> Value {
        let mut body = json!({"name": self.name});
        if !self.registered.is_empty() {
            let credential_provider = api_key_credential_provider(REGION);
            let providers: serde_json::Map<String, Value> = self
                .registered
                .iter()
                .map(|provider| {
                    let mut configuration = json!({"credentialProvider": credential_provider});
                    if let Some(url) = provider.named_url {
                        configuration["url"] = json!(url);
                    }
                    (provider.id.to_string(), configuration)
                })
                .collect();
            body[PROVIDER_MAP] = Value::Object(providers);
        }
        body
    }
}

/// The provider map `body` reports, or a panic naming the face that dropped it.
fn provider_map<'a>(case: &str, face: &str, body: &'a Value) -> &'a Value {
    body.get(PROVIDER_MAP)
        .unwrap_or_else(|| panic!("case {case:?}: {face} must report {PROVIDER_MAP}, got {body}"))
}

/// Assert the map `face` reported carries the built-in provider with its whole descriptor, an
/// entry for each of `registered` at the URL that provider resolved to, and nothing else.
///
/// The built-in descriptor itself is checked by the one reading of it this test binary holds
/// ([`assert_built_in_provider`]); what is added here is a category read back from the far end
/// of each published catalogue, and the third-party entries beside it.
fn assert_providers(case: &str, face: &str, reported: &Value, registered: &[Provider]) {
    let ids: Vec<&str> = registered.iter().map(|provider| provider.id).collect();
    assert_built_in_provider(case, face, reported, &ids);

    for (check, category) in CATEGORIES_AT_THE_FAR_END {
        assert_eq!(
            reported.pointer(&format!(
                "/{BUILT_IN_PROVIDER}/providerCapabilities/{check}/outputType/fields/{category}\
                 /fields/confidenceScore/paramType"
            )),
            Some(&json!("decimal")),
            "case {case:?}: {face} reports {check}'s {category} category with the provider's \
             confidence in it, got {reported}"
        );
    }

    for provider in registered {
        let entry = reported.pointer(&format!("/{}", provider.id)).unwrap_or_else(|| {
            panic!("case {case:?}: {face} reports {}, got {reported}", provider.id)
        });
        assert_eq!(
            entry.get("url").and_then(Value::as_str),
            Some(provider.expected_url),
            "case {case:?}: {face} reports {} at the URL it was registered at, got {entry}",
            provider.id
        );
        assert!(
            entry.pointer("/credentialProvider/apiKey/arn").is_some(),
            "case {case:?}: {face} reports the credential provider {} is called with, got \
             {entry}",
            provider.id
        );
    }
}

/// The entry `ListPolicyEngines` carries for `policy_engine_id`, if the page carries one.
async fn listed_entry(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    policy_engine_id: &str,
) -> Option<Value> {
    let listed = send(router, "GET", "/policy-engines?maxResults=100", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected HTTP 200 from ListPolicyEngines, got {} ({})",
        listed.status, listed.body
    );
    listed
        .body
        .get("policyEngines")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ListPolicyEngines reports an array of engines, got {}",
                listed.body
            )
        })
        .iter()
        .find(|entry| text(entry, "policyEngineId") == policy_engine_id)
        .cloned()
}

/// RULE: the DELETE's own answer reports the engine's provider map, exactly as the read taken
/// before it did — a retirement reports the engine, so it loses no member of it — and while
/// the retirement is under way the read and the `ListPolicyEngines` entry of that engine report
/// that same map.
#[tokio::test]
async fn a_policy_engine_on_its_way_out_reports_its_providers_on_every_face() {
    for row in rows() {
        let router = router();
        let case = row.case;
        let created = create_policy_engine(&router, &row.body()).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreatePolicyEngine, got {} ({})",
            created.status, created.body
        );
        let policy_engine_id = text(&created.body, "policyEngineId");
        assert_providers(
            case,
            "CreatePolicyEngine",
            provider_map(case, "CreatePolicyEngine", &created.body),
            row.registered,
        );

        if row.settled_before_delete {
            poll_policy_engine_until(
                &router,
                &policy_engine_id,
                case,
                "the engine settling ACTIVE",
                |answer| answer.status == 200 && text(&answer.body, "status") == "ACTIVE",
            )
            .await;
        }

        let read = get_policy_engine(&router, &policy_engine_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetPolicyEngine to answer before the deletion, got {} ({})",
            read.status, read.body
        );
        let before = provider_map(case, "GetPolicyEngine", &read.body).clone();
        assert_providers(case, "GetPolicyEngine", &before, row.registered);

        let deleted = delete_policy_engine(&router, &policy_engine_id).await;
        assert_eq!(
            deleted.status, 202,
            "case {case:?}: expected HTTP 202 from DeletePolicyEngine, got {} ({})",
            deleted.status, deleted.body
        );
        let retired = provider_map(case, "DeletePolicyEngine", &deleted.body).clone();
        assert_providers(case, "DeletePolicyEngine", &retired, row.registered);
        assert_eq!(
            retired, before,
            "case {case:?}: the deletion reports the providers the read of the same engine \
             reported {before}, got {retired}"
        );

        // The deletion is asynchronous, so the engine is readable in `DELETING` until the
        // clock makes its removal due — the status a caller polls completion by — and an
        // engine this account still holds is still listed.
        let pending = get_policy_engine(&router, &policy_engine_id).await;
        assert_eq!(
            (pending.status, text(&pending.body, "status")),
            (200, STATUS_DELETING.to_string()),
            "case {case:?}: the engine reads {STATUS_DELETING} while its retirement is under \
             way, got {} ({})",
            pending.status,
            pending.body
        );
        let while_deleting = provider_map(case, "GetPolicyEngine while DELETING", &pending.body);
        assert_eq!(
            while_deleting, &retired,
            "case {case:?}: a read while the retirement is under way reports the providers the \
             deletion reported {retired}, got {while_deleting}"
        );

        let entry = listed_entry(&router, case, &policy_engine_id)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: an engine whose retirement is under way is still listed, got \
                     no entry for {policy_engine_id}"
                )
            });
        assert_eq!(
            text(&entry, "status"),
            STATUS_DELETING,
            "case {case:?}: the listing entry reports the status the read reports, got {entry}"
        );
        let listed = provider_map(case, "ListPolicyEngines entry while DELETING", &entry);
        assert_eq!(
            listed, &retired,
            "case {case:?}: the listing entry reports the providers the read of the same engine \
             reports {retired}, got {listed}"
        );
    }
}
