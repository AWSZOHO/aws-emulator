// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the per-element projection `ListProfiles` answers with.
//!
//! The rule under test: a listing whose element shape IS the structure the scalar read
//! answers with projects every element through that same complete serializer, so each
//! listed element reports every member the stored resource holds — including the trusted
//! identity propagation settings every profile holds, whichever fields the write that
//! last touched them named — for every resource in the store and on every page.
//!
//! `ListProfiles` is `GET /profiles` with output `profiles` targeting `ProfileDetails`,
//! a list of `ProfileDetail` — the very shape `GetProfile`, `CreateProfile`,
//! `UpdateProfile` and the enablement operations answer with
//! (`smithy_query(query="operation", operation="ListProfiles,GetProfile")`,
//! `model_path="services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json"`).
//! So a listed element is not a reduced summary: it carries `tipConfiguration`, "the
//! trusted identity propagation (TIP) settings of the profile"
//! (`smithy_query(query="shape", shape="ProfileDetail")`), whose `status` is `@required`
//! inside the structure.
//!
//! The rows differ along what the rule generalises over: how much of `tipConfiguration` a
//! create filled in (nothing, the required field alone, the required field with a subject
//! type, every field — spanning both values of `TipSubjectType` and both of
//! `TipSubjectSource`), which other optional members the create carried, how many profiles
//! the one store holds, how large a page the listing is asked for, which operation wrote
//! the record last (the create, a partial update, the enablement pair or the
//! attribute-mapping pair), and which name the profile is stored under (every length bound
//! and character class `ResourceName` admits, generated names included).
//!
//! The harness below is local to this suite, as in each sibling suite.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region this suite signs for.
const REGION: &str = "us-west-2";

/// The account every emulated ARN carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The `status` a profile's trusted identity propagation settings carry when nothing
/// submitted any: "If you omit this parameter, the profile doesn't use TIP"
/// (`smithy_query(query="doc", shape="CreateProfileRequest", member="tipConfiguration")`),
/// and `DISABLED` is the value whose sessions "don't include these keys"
/// (`smithy_query(query="shape", shape="TipConfiguration")`, member `status`).
const TIP_STATUS_OFF: &str = "DISABLED";

/// The `subjectSource` those settings carry when the write that last touched them named
/// none: "`x509Subject/CN` (default)"
/// (`smithy_query(query="shape", shape="TipConfiguration")`, member `subjectSource`).
const DEFAULT_TIP_SUBJECT_SOURCE: &str = "x509Subject/CN";

struct Client {
    router: MultiServiceRouter,
}

/// One HTTP answer: the status and the parsed JSON body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The `profile` member of a successful answer.
    fn profile(&self, case: &str) -> Value {
        self.body
            .pointer("/profile")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a profile member, got {self:?}"))
    }
}

impl Client {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_rolesanywhere_rolesanywhere::EmulatedService::new(engine),
        );
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            // The SigV4 credential scope is how the router resolves the service and how
            // the handler learns the request's Region.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/rolesanywhere/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .body(payload)
            .expect("build request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer { status, body }
    }

    async fn create_profile(&self, body: Value) -> Answer {
        self.send("POST", "/profiles", Some(body)).await
    }

    async fn get_profile(&self, id: &str) -> Answer {
        self.send("GET", &format!("/profile/{id}"), None).await
    }

    async fn update_profile(&self, id: &str, body: Value) -> Answer {
        self.send("PATCH", &format!("/profile/{id}"), Some(body))
            .await
    }

    async fn enable_profile(&self, id: &str) -> Answer {
        self.send("POST", &format!("/profile/{id}/enable"), None)
            .await
    }

    async fn disable_profile(&self, id: &str) -> Answer {
        self.send("POST", &format!("/profile/{id}/disable"), None)
            .await
    }

    /// `PUT /profiles/{profileId}/mappings` — `certificateField` and `mappingRules` travel
    /// in the body, neither carrying an HTTP binding.
    async fn put_attribute_mapping(
        &self,
        id: &str,
        certificate_field: &str,
        specifiers: &[&str],
    ) -> Answer {
        let rules: Vec<Value> = specifiers
            .iter()
            .map(|specifier| json!({"specifier": specifier}))
            .collect();
        self.send(
            "PUT",
            &format!("/profiles/{id}/mappings"),
            Some(json!({"certificateField": certificate_field, "mappingRules": rules})),
        )
        .await
    }

    /// `DELETE /profiles/{profileId}/mappings` — `certificateField` and `specifiers` are
    /// `@httpQuery` members, and a list-typed one repeats its name once per element.
    async fn delete_attribute_mapping(
        &self,
        id: &str,
        certificate_field: &str,
        specifiers: &[&str],
    ) -> Answer {
        let mut uri = format!("/profiles/{id}/mappings?certificateField={certificate_field}");
        for specifier in specifiers {
            uri.push_str("&specifiers=");
            uri.push_str(specifier);
        }
        self.send("DELETE", &uri, None).await
    }

    async fn list_profiles(&self, query: &str) -> Answer {
        self.send("GET", &format!("/profiles{query}"), None).await
    }

    /// Every element the listing reports, walked page by page with `page_size` elements
    /// per page (the whole listing in one page when it is `None`).
    async fn listed_elements(&self, case: &str, page_size: Option<i32>) -> Vec<Value> {
        let mut elements = Vec::new();
        let mut token: Option<String> = None;
        // A generous bound on the walk: it only has to outlast the rows this suite stores,
        // and it turns a paging bug into a failure instead of a hang.
        for _ in 0..64 {
            let mut query = String::new();
            let mut separator = '?';
            if let Some(size) = page_size {
                query.push_str(&format!("{separator}pageSize={size}"));
                separator = '&';
            }
            if let Some(cursor) = token.as_deref() {
                query.push_str(&format!("{separator}nextToken={cursor}"));
            }
            let answer = self.list_profiles(&query).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected ListProfiles 200 for {query:?}, got {answer:?}"
            );
            let page = answer
                .body
                .get("profiles")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a profiles list, got {answer:?}")
                });
            elements.extend(page);
            match answer.body.get("nextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => return elements,
            }
        }
        panic!("case {case:?}: ListProfiles never ran out of pages, got {elements:?}")
    }
}

/// An IAM role ARN a profile can vend credentials for.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// Every value `TipStatus` accepts
/// (`smithy_query(query="shape", shape="TipStatus")`,
/// `model_path="services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json"`).
const TIP_STATUSES: &[&str] = &["ENABLED", "DISABLED"];

/// Every value `TipSubjectSource` accepts, plus the case a write names none
/// (`smithy_query(query="shape", shape="TipSubjectSource")`).
const TIP_SUBJECT_SOURCES: &[Option<&str>] = &[None, Some("x509SAN/URI"), Some("x509Subject/CN")];

/// Every value `TipSubjectType` accepts, plus the case a write names none
/// (`smithy_query(query="shape", shape="TipSubjectType")`).
const TIP_SUBJECT_TYPES: &[Option<&str>] = &[None, Some("user"), Some("workload")];

/// One row per set of trusted identity propagation settings a create can carry: the
/// settings a create names nothing at all (`None`), then every combination the model
/// allows — each `TipStatus` value, with and without each `TipSubjectSource` value, with
/// and without each `TipSubjectType` value.
fn modelled_tip_rows() -> Vec<(String, Option<Value>)> {
    let mut rows: Vec<(String, Option<Value>)> = vec![("tip-configuration-absent".into(), None)];
    for status in TIP_STATUSES {
        for subject_source in TIP_SUBJECT_SOURCES {
            for subject_type in TIP_SUBJECT_TYPES {
                let mut submitted = json!({ "status": status });
                let fields = submitted.as_object_mut().expect("an object");
                if let Some(subject_source) = subject_source {
                    fields.insert("subjectSource".to_string(), json!(subject_source));
                }
                if let Some(subject_type) = subject_type {
                    fields.insert("subjectType".to_string(), json!(subject_type));
                }
                rows.push((
                    format!(
                        "status={status} subjectSource={subject_source:?} \
                         subjectType={subject_type:?}"
                    ),
                    Some(submitted),
                ));
            }
        }
    }
    rows
}

/// Every set of TIP settings the model allows reaches a listed element whole: the listing
/// projects each element through the complete `ProfileDetail` serializer, so each element
/// reports the settings its own write left on the record — the submitted fields as
/// submitted, each omitted field at its own documented default — and reports them
/// identically to the scalar read, on every page size.
///
/// The rows span what the rule generalises over inside the structure: both `TipStatus`
/// values, each `TipSubjectSource` value and none, each `TipSubjectType` value and none,
/// plus a create naming no settings at all.
#[tokio::test]
async fn every_modelled_tip_configuration_reaches_a_listed_element_whole() {
    let client = Client::new();
    let rows = modelled_tip_rows();

    let mut stored: Vec<(String, Option<Value>, String)> = Vec::new();
    for (index, (case, submitted)) in rows.iter().enumerate() {
        // `ResourceName` is `^[ a-zA-Z0-9-_]*$` of 1-255 characters
        // (`smithy_query(query="shape", shape="ProfileDetail")`, member `name`), so the row
        // index names the profile.
        let mut body = json!({
            "name": format!("tip row {index}"),
            "roleArns": [role_arn("TipRow")],
        });
        if let Some(submitted) = submitted {
            body.as_object_mut()
                .expect("an object")
                .insert("tipConfiguration".to_string(), submitted.clone());
        }
        let created = client.create_profile(body).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected CreateProfile 201, got {created:?}"
        );
        let id = created
            .profile(case)
            .get("profileId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case:?}: a create must mint a profileId"));
        stored.push((case.clone(), submitted.clone(), id));
    }

    for page_size in [None, Some(1), Some(7)] {
        let paging = match page_size {
            None => "whole listing".to_string(),
            Some(size) => format!("pageSize={size}"),
        };
        let elements = client.listed_elements(&paging, page_size).await;
        assert_eq!(
            elements.len(),
            stored.len(),
            "case {paging:?}: expected {} elements, got {elements:?}",
            stored.len()
        );

        for (row, submitted, id) in &stored {
            let case = format!("{paging}/{row}");
            let listed = element_for(&case, &elements, id);
            let expected = expected_tip_configuration(submitted.as_ref());
            let actual = listed.get("tipConfiguration").cloned();
            assert_eq!(
                actual.as_ref(),
                Some(&expected),
                "case {case:?}: the listed element must carry tipConfiguration {expected:?}, \
                 got {actual:?}"
            );

            let read = client.get_profile(id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected GetProfile 200, got {read:?}"
            );
            assert_eq!(
                listed,
                read.profile(&case),
                "case {case:?}: the listed element must report the record GetProfile answers \
                 with, got {listed:?}"
            );
        }
    }
}

/// The `tipConfiguration` a profile holds once `submitted` (the `tipConfiguration` member
/// of the write that last carried it, or `None` when no write carried one) is written to
/// it: the submitted settings with every field they omit at that field's own default, and
/// propagation off with the default subject source when nothing submitted any.
///
/// `subjectType` has no documented default — "If you omit this field, sessions don't
/// include that key" (`smithy_query(query="shape", shape="TipConfiguration")`) — so
/// settings that do not name one carry none.
fn expected_tip_configuration(submitted: Option<&Value>) -> Value {
    let status = submitted
        .and_then(|held| held.get("status"))
        .cloned()
        .unwrap_or_else(|| json!(TIP_STATUS_OFF));
    let subject_source = submitted
        .and_then(|held| held.get("subjectSource"))
        .cloned()
        .unwrap_or_else(|| json!(DEFAULT_TIP_SUBJECT_SOURCE));
    let mut expected = json!({"status": status, "subjectSource": subject_source});
    if let Some(subject_type) = submitted.and_then(|held| held.get("subjectType")) {
        expected
            .as_object_mut()
            .expect("an object")
            .insert("subjectType".to_string(), subject_type.clone());
    }
    expected
}

/// The create bodies this suite stores in ONE account, spanning how much of
/// `tipConfiguration` a create fills in and which other optional members it carries.
fn create_rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "no-tip-configuration",
            json!({"name": "plain profile", "roleArns": [role_arn("Plain")]}),
        ),
        (
            "no-tip-configuration-every-other-member",
            json!({
                "name": "every other member",
                "roleArns": [role_arn("Full"), role_arn("team/Nested")],
                "managedPolicyArns": ["arn:aws:iam::aws:policy/AdministratorAccess"],
                "sessionPolicy": "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Deny\"}]}",
                "durationSeconds": 7200,
                "enabled": true,
                "requireInstanceProperties": true,
                "acceptRoleSessionName": true,
                "tags": [{"key": "env", "value": "test"}],
            }),
        ),
        (
            "tip-status-alone",
            json!({
                "name": "tip status alone",
                "roleArns": [role_arn("TipStatus")],
                "tipConfiguration": {"status": "ENABLED"},
            }),
        ),
        (
            "tip-off-with-subject-type",
            json!({
                "name": "tip off",
                "roleArns": [role_arn("TipOff")],
                "tipConfiguration": {"status": "DISABLED", "subjectType": "user"},
            }),
        ),
        (
            "tip-every-field",
            json!({
                "name": "tip every field",
                "roleArns": [role_arn("TipFull")],
                "tipConfiguration": {
                    "status": "ENABLED",
                    "subjectType": "workload",
                    "subjectSource": "x509SAN/URI",
                },
            }),
        ),
        (
            "tip-subject-source-alone",
            json!({
                "name": "tip subject source",
                "roleArns": [role_arn("TipSource")],
                "tipConfiguration": {"status": "ENABLED", "subjectSource": "x509Subject/CN"},
            }),
        ),
    ]
}

/// Store every row in one account and hand back each row's case label, create body and
/// minted `profileId`.
async fn stored_profiles(client: &Client) -> Vec<(&'static str, Value, String)> {
    let mut stored = Vec::new();
    for (case, body) in create_rows() {
        let created = client.create_profile(body.clone()).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected CreateProfile 201, got {created:?}"
        );
        let id = created
            .profile(case)
            .get("profileId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case:?}: a create must mint a profileId"));
        stored.push((case, body, id));
    }
    stored
}

/// The element of `elements` reporting `id`.
fn element_for(case: &str, elements: &[Value], id: &str) -> Value {
    elements
        .iter()
        .find(|entry| entry.get("profileId").and_then(Value::as_str) == Some(id))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {id} must appear in {elements:?}"))
}

/// Every listed element is the whole stored record — the same `ProfileDetail` the scalar
/// read answers with, trusted identity propagation settings included.
#[tokio::test]
async fn every_listed_element_is_the_record_the_scalar_read_answers_with() {
    let client = Client::new();
    let stored = stored_profiles(&client).await;
    let elements = client.listed_elements("whole listing", None).await;
    assert_eq!(
        elements.len(),
        stored.len(),
        "case \"whole listing\": expected {} elements, got {elements:?}",
        stored.len()
    );

    for (case, body, id) in &stored {
        let listed = element_for(case, &elements, id);
        let read = client.get_profile(id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetProfile 200, got {read:?}"
        );
        assert_eq!(
            listed,
            read.profile(case),
            "case {case:?}: the listed element must report the record GetProfile answers \
             with, got {listed:?}"
        );

        let expected = expected_tip_configuration(body.get("tipConfiguration"));
        let actual = listed.get("tipConfiguration").cloned();
        assert_eq!(
            actual.as_ref(),
            Some(&expected),
            "case {case:?}: the listed element must carry tipConfiguration {expected:?}, got \
             {actual:?}"
        );
    }
}

/// The projection is per element and does not depend on how the listing is paged: every
/// page size reports the same complete elements as the single-page listing.
#[tokio::test]
async fn the_element_projection_is_complete_on_every_page_size() {
    let client = Client::new();
    let stored = stored_profiles(&client).await;
    let whole = client.listed_elements("whole listing", None).await;

    for page_size in [1, 2, 3, 5, 100] {
        let case = format!("pageSize={page_size}");
        let paged = client.listed_elements(&case, Some(page_size)).await;
        assert_eq!(
            paged.len(),
            whole.len(),
            "case {case:?}: paging must enumerate every profile exactly once, got {paged:?}"
        );
        for (row, body, id) in &stored {
            let listed = element_for(&case, &paged, id);
            assert_eq!(
                listed,
                element_for(&case, &whole, id),
                "case {case:?}/{row}: a paged element must equal the single-page element, got \
                 {listed:?}"
            );
            let expected = expected_tip_configuration(body.get("tipConfiguration"));
            let actual = listed.get("tipConfiguration").cloned();
            assert_eq!(
                actual.as_ref(),
                Some(&expected),
                "case {case:?}/{row}: the listed element must carry tipConfiguration \
                 {expected:?}, got {actual:?}"
            );
        }
    }
}

/// A listed element reports what the LAST write to the profile left on it: settings an
/// update wrote replace the ones the create stored, "a field that you omit returns to its
/// default" (`smithy_query(query="doc", shape="UpdateProfileRequest",
/// member="tipConfiguration")`).
#[tokio::test]
async fn a_listed_element_reports_the_tip_settings_a_later_update_wrote() {
    // The rows differ along which fields the update's settings name, so each one exercises
    // both the replacement and the per-field defaulting.
    let updates = [
        ("update-status-alone", json!({"status": "ENABLED"})),
        (
            "update-status-and-subject-type",
            json!({"status": "DISABLED", "subjectType": "workload"}),
        ),
        (
            "update-every-field",
            json!({"status": "ENABLED", "subjectType": "user", "subjectSource": "x509SAN/URI"}),
        ),
    ];

    for (case, submitted) in updates {
        let client = Client::new();
        let stored = stored_profiles(&client).await;
        // Update the row whose create already carried every field, so the assertion is
        // about the update's settings and not about the create's.
        let (_, _, id) = stored
            .iter()
            .find(|(row, _, _)| *row == "tip-every-field")
            .expect("the every-field row is stored");

        let updated = client
            .update_profile(id, json!({"tipConfiguration": submitted.clone()}))
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected UpdateProfile 200, got {updated:?}"
        );

        let expected = expected_tip_configuration(Some(&submitted));
        let elements = client.listed_elements(case, Some(2)).await;
        let listed = element_for(case, &elements, id);
        let actual = listed.get("tipConfiguration").cloned();
        assert_eq!(
            actual.as_ref(),
            Some(&expected),
            "case {case:?}: the listed element must carry the updated tipConfiguration \
             {expected:?}, got {actual:?}"
        );
        assert_eq!(
            listed,
            updated.profile(case),
            "case {case:?}: the listed element must equal the record the update answered \
             with, got {listed:?}"
        );

        // Every other profile keeps the settings its own create wrote: the update touched
        // one record, and the projection reports each element from its own record.
        for (row, body, other) in &stored {
            if other == id {
                continue;
            }
            let element = element_for(case, &elements, other);
            let expected_other = expected_tip_configuration(body.get("tipConfiguration"));
            let actual_other = element.get("tipConfiguration").cloned();
            assert_eq!(
                actual_other.as_ref(),
                Some(&expected_other),
                "case {case:?}/{row}: an untouched profile must still be listed with \
                 tipConfiguration {expected_other:?}, got {actual_other:?}"
            );
        }
    }
}

/// The projection is the stored record, whichever operation wrote it last: every operation
/// that answers with a `ProfileDetail` answers with the same record the listing projects,
/// so a listed element never lags behind, and never drops a member, after a write the
/// listing itself did not perform.
///
/// The rows span the write paths that touch a stored profile: the enablement pair, a
/// partial update, and the attribute-mapping pair. None of them names TIP settings, and
/// none of them is modelled to change any ("If you omit this parameter, the TIP settings
/// don't change", `smithy_query(query="doc", shape="UpdateProfileRequest",
/// member="tipConfiguration")`), so each listed element still reports the settings its own
/// create wrote.
#[tokio::test]
async fn a_listed_element_is_the_record_every_write_path_answers_with() {
    // `x509Subject` is a value of `CertificateField`
    // (`smithy_query(query="shape", shape="CertificateField")`) and `CN` a specifier of that
    // field, as `PutAttributeMapping` documents its mapping rules.
    const CERTIFICATE_FIELD: &str = "x509Subject";
    const SPECIFIERS: &[&str] = &["CN"];

    let writes = [
        "enable",
        "disable",
        "update",
        "put-attribute-mapping",
        "delete-attribute-mapping",
    ];

    for case in writes {
        let client = Client::new();
        let stored = stored_profiles(&client).await;
        // The written row is the one whose create carried every TIP field, so the
        // assertion about the settings is about a complete structure and not about the
        // defaults alone.
        let (_, written_body, id) = stored
            .iter()
            .find(|(row, _, _)| *row == "tip-every-field")
            .expect("the every-field row is stored");

        let written = match case {
            "enable" => client.enable_profile(id).await,
            "disable" => client.disable_profile(id).await,
            "update" => {
                client
                    .update_profile(id, json!({"name": "renamed profile", "durationSeconds": 3600}))
                    .await
            }
            "put-attribute-mapping" => {
                client
                    .put_attribute_mapping(id, CERTIFICATE_FIELD, SPECIFIERS)
                    .await
            }
            "delete-attribute-mapping" => {
                // A delete can only remove a mapping some put placed, so seed one first.
                let seeded = client
                    .put_attribute_mapping(id, CERTIFICATE_FIELD, SPECIFIERS)
                    .await;
                assert_eq!(
                    seeded.status, 200,
                    "case {case:?}: expected PutAttributeMapping 200, got {seeded:?}"
                );
                client
                    .delete_attribute_mapping(id, CERTIFICATE_FIELD, SPECIFIERS)
                    .await
            }
            other => panic!("case {other:?}: this suite drives no such write"),
        };
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected the write to be served with 200, got {written:?}"
        );

        let elements = client.listed_elements(case, Some(2)).await;
        let listed = element_for(case, &elements, id);
        assert_eq!(
            listed,
            written.profile(case),
            "case {case:?}: the listed element must equal the record the write answered \
             with, got {listed:?}"
        );
        let read = client.get_profile(id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected GetProfile 200, got {read:?}"
        );
        assert_eq!(
            listed,
            read.profile(case),
            "case {case:?}: the listed element must equal the record the scalar read \
             answers with, got {listed:?}"
        );

        // Every element, written or not, still reports the TIP settings its create wrote.
        for (row, body, each) in &stored {
            let element = element_for(case, &elements, each);
            let expected = expected_tip_configuration(body.get("tipConfiguration"));
            let actual = element.get("tipConfiguration").cloned();
            assert_eq!(
                actual.as_ref(),
                Some(&expected),
                "case {case:?}/{row}: the listed element must carry tipConfiguration \
                 {expected:?}, got {actual:?}"
            );
        }
        // Stated once more for the written row, so a failure names the write that dropped
        // the settings rather than only the row.
        let expected_written = expected_tip_configuration(written_body.get("tipConfiguration"));
        let actual_written = listed.get("tipConfiguration").cloned();
        assert_eq!(
            actual_written.as_ref(),
            Some(&expected_written),
            "case {case:?}: a write naming no TIP settings must leave the listed element \
             carrying tipConfiguration {expected_written:?}, got {actual_written:?}"
        );
    }
}

/// One row per name a profile can be stored under, with the TIP settings its create
/// carries.
///
/// `ProfileDetail$name` is a `ResourceName`: 1 to 255 characters matching
/// `^[ a-zA-Z0-9-_]*$` (`smithy_query(query="shape", shape="ProfileDetail")`, member
/// `name`, and `smithy_query(query="shape", shape="ResourceName")`). The rows span both
/// published length bounds and each class of character that pattern admits — letters of
/// either case, digits, the space, the hyphen and the underscore — including the
/// machine-generated form a probe or an infrastructure tool mints, with and without
/// submitted settings.
fn name_rows() -> Vec<(&'static str, String, Option<Value>)> {
    vec![
        ("shortest-name", "a".to_string(), None),
        ("longest-name", "n".repeat(255), None),
        ("name-with-spaces", "profile with spaces".to_string(), None),
        (
            "generated-name",
            "probe-rolesanywhere-ts-0f31ad7c".to_string(),
            None,
        ),
        (
            "every-character-class",
            "Profile_09 name-X".to_string(),
            Some(json!({
                "status": "ENABLED",
                "subjectSource": "x509SAN/URI",
                "subjectType": "workload",
            })),
        ),
        (
            "longest-name-with-settings",
            format!("Z{}", "m".repeat(254)),
            Some(json!({"status": "ENABLED"})),
        ),
    ]
}

/// The completeness of a listed element is a property of the stored record, not of the
/// profile's name: every name `ResourceName` admits reaches an element carrying the whole
/// `ProfileDetail` — trusted identity propagation settings included, at whatever its own
/// write left them — and a name one character past the published upper bound stores no
/// profile for the listing to report at all.
#[tokio::test]
async fn the_element_projection_does_not_depend_on_the_profile_name() {
    let client = Client::new();

    let mut stored: Vec<(&'static str, Option<Value>, String)> = Vec::new();
    for (case, name, submitted) in name_rows() {
        let mut body = json!({
            "name": name,
            "roleArns": [role_arn("NamedRow")],
        });
        if let Some(submitted) = &submitted {
            body.as_object_mut()
                .expect("an object")
                .insert("tipConfiguration".to_string(), submitted.clone());
        }
        let created = client.create_profile(body).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected CreateProfile 201, got {created:?}"
        );
        let profile = created.profile(case);
        assert_eq!(
            profile.get("name").and_then(Value::as_str),
            Some(name.as_str()),
            "case {case:?}: the create must store the name it was given, got {profile:?}"
        );
        let id = profile
            .get("profileId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| panic!("case {case:?}: a create must mint a profileId"));
        stored.push((case, submitted, id));
    }

    // One character past the upper length bound is not a profile, so nothing of it can
    // reach the listing.
    let over_bound = client
        .create_profile(json!({
            "name": "o".repeat(256),
            "roleArns": [role_arn("TooLong")],
        }))
        .await;
    assert_eq!(
        over_bound.status, 400,
        "case \"name one past the 255-character bound\": expected a validation refusal, got \
         {over_bound:?}"
    );

    for page_size in [None, Some(2)] {
        let paging = match page_size {
            None => "whole listing".to_string(),
            Some(size) => format!("pageSize={size}"),
        };
        let elements = client.listed_elements(&paging, page_size).await;
        assert_eq!(
            elements.len(),
            stored.len(),
            "case {paging:?}: expected {} elements, got {elements:?}",
            stored.len()
        );

        for (row, submitted, id) in &stored {
            let case = format!("{paging}/{row}");
            let listed = element_for(&case, &elements, id);
            let expected = expected_tip_configuration(submitted.as_ref());
            let actual = listed.get("tipConfiguration").cloned();
            assert_eq!(
                actual.as_ref(),
                Some(&expected),
                "case {case:?}: the listed element must carry tipConfiguration {expected:?}, \
                 got {actual:?}"
            );

            let read = client.get_profile(id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected GetProfile 200, got {read:?}"
            );
            assert_eq!(
                listed,
                read.profile(&case),
                "case {case:?}: the listed element must report the record GetProfile answers \
                 with, got {listed:?}"
            );
        }
    }
}
