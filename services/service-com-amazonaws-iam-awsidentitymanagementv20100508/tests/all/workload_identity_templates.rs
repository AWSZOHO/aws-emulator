// SPDX-License-Identifier: CC0-1.0

//! Workload identity TEMPLATES and what they make of the provider they are created under,
//! end to end over the awsQuery wire.
//!
//! The rule under test: a workload identity template is a SUBORDINATE entity of the provider
//! it was created under, so while one still references a provider IAM refuses that provider's
//! delete with `DeleteConflictException` (HTTP 409) and the provider is left exactly as it
//! was; the delete is served only once nothing references it any more. The template itself is
//! held under its own ARN — a create fills that record, a read reports it and a delete forgets
//! it — so the reference the refusal is read from is real state rather than a flag.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over (how many
//! templates reference the provider, which optional members they carry, the shape of the
//! pattern they render identifiers from, which provider they reference, and how an ARN fails
//! to name a held resource), so no single request is the specification.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, XML members) of resources that were PERSISTED. The
//! awsQuery harness (`call`, `element`, `optional`, `error_code`, `param`, `borrowed`) is the
//! one `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs` own and every suite in
//! this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, optional, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The awsQuery error code and status `DeleteConflictException` carries
/// (`smithy_query(query="operation", operation="DeleteWorkloadIdentityProvider")` ->
/// `awsQueryError {code: DeleteConflict, httpResponseCode: 409}`).
const DELETE_CONFLICT_CODE: &str = "DeleteConflict";
const DELETE_CONFLICT_STATUS: u16 = 409;

/// The sentence IAM refuses the delete of a resource whose subordinate entities still
/// reference it with — fixed text for this error class, carrying nothing of the request.
const DELETE_CONFLICT_MESSAGE: &str =
    "Cannot delete entity, must delete the resources that reference it first.";

/// The awsQuery error code and status `NoSuchEntityException` carries.
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";
const NO_SUCH_ENTITY_STATUS: u16 = 404;

/// The awsQuery error code and status `EntityAlreadyExistsException` carries.
const ENTITY_ALREADY_EXISTS_CODE: &str = "EntityAlreadyExists";
const ENTITY_ALREADY_EXISTS_STATUS: u16 = 409;

/// The awsQuery error code and status `InvalidInputException` carries.
const INVALID_INPUT_CODE: &str = "InvalidInput";
const INVALID_INPUT_STATUS: u16 = 400;

/// The prefix IAM gives an ACCOUNT-scoped template's id: "IAM prefixes it with AWTA for an
/// account-scoped template" (`CreateWorkloadIdentityTemplateResponse$TemplateId`).
const ACCOUNT_TEMPLATE_ID_PREFIX: &str = "AWTA";

/// One template a row creates: the members that decide what the create stores and what a read
/// reports back.
struct Template {
    /// `Name` — the leaf of the template's own resource ARN (len 1..128, `^[A-Za-z0-9_-]+$`).
    name: &'static str,
    /// `PathPattern` — "the pattern that workload identifiers are rendered from", whose
    /// grammar `WorkloadIdentityTemplatePathPatternType` publishes: slash-delimited segments,
    /// each a plain literal or exactly one whole placeholder, at least one placeholder.
    path_pattern: &'static str,
    /// `PathPrefix` — "the namespace between the provider's naming root and the rendered
    /// pattern", which a template need not carry.
    path_prefix: Option<&'static str>,
    /// `Description`, which a template need not carry.
    description: Option<&'static str>,
    /// `AttestationPolicy`, which "is optional on this operation".
    attestation_policy: Option<&'static str>,
    /// The tags the create attaches, in request order.
    tags: &'static [(&'static str, &'static str)],
}

impl Template {
    /// The create's parameters for this template under the provider at `provider_arn`.
    fn params(&self, provider_arn: &str) -> Vec<(String, String)> {
        let mut params = vec![
            param("Name", self.name),
            param("WorkloadIdentityProviderArn", provider_arn),
            param("PathPattern", self.path_pattern),
        ];
        if let Some(prefix) = self.path_prefix {
            params.push(param("PathPrefix", prefix));
        }
        if let Some(description) = self.description {
            params.push(param("Description", description));
        }
        if let Some(policy) = self.attestation_policy {
            params.push(param("AttestationPolicy", policy));
        }
        for (index, (key, value)) in self.tags.iter().enumerate() {
            let position = index + 1;
            params.push(param(&format!("Tags.member.{position}.Key"), key));
            params.push(param(&format!("Tags.member.{position}.Value"), value));
        }
        params
    }
}

/// An attestation policy document: text the modelled `policyDocumentType` admits.
const ATTESTATION_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"sts:AssumeWorkloadIdentity","Principal":"*"}]}"#;

/// The table: templates whose patterns span one placeholder alone, a literal before a
/// placeholder and several segments mixing both, with the optional members present and absent
/// and tag counts from none to several.
const TEMPLATES: &[Template] = &[
    Template {
        name: "PaymentsFleet",
        path_pattern: "{aws:WorkloadAttestation/aws/eks/ClusterName}/prod/{aws:WorkloadAttestation/aws/eks/Namespace}",
        path_prefix: Some("payments"),
        description: Some("The payments fleet's workloads"),
        attestation_policy: Some(ATTESTATION_POLICY),
        tags: &[("env", "prod"), ("team", "payments")],
    },
    Template {
        name: "bare-template",
        path_pattern: "{aws:WorkloadAttestation/aws/ec2/InstanceId}",
        path_prefix: None,
        description: None,
        attestation_policy: None,
        tags: &[],
    },
    Template {
        name: "nested_prefix-3",
        path_pattern: "prod/{aws:WorkloadAttestation/aws/eks/ServiceAccountName}",
        path_prefix: Some("payments/eu-west/prod"),
        description: None,
        attestation_policy: Some(ATTESTATION_POLICY),
        tags: &[("zeta", "last")],
    },
];

/// The ARN a provider named `name` in `collection` carries.
fn provider_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-provider/{name}")
}

/// The ARN a template named `name` in `collection` carries.
fn template_arn(collection: &str, name: &str) -> String {
    format!("arn:aws:iam::{collection}:workload-identity-template/{name}")
}

/// Create a `SPIFFE` provider named `name` claiming `domain`, and answer its ARN.
async fn create_provider(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    domain: &str,
) -> String {
    let params = vec![
        param("ProviderName", name),
        param("Scheme", "SPIFFE"),
        param("WorkloadIdentityDomain", domain),
    ];
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture provider must be created, got {status} with body {body}"
    );
    provider_arn(account_id(), name)
}

/// Create the template `case` names under `provider_arn`, asserting it is served, and answer
/// the response body.
async fn create_template(
    router: &MultiServiceRouter,
    case: &str,
    provider_arn: &str,
    template: &Template,
) -> String {
    let params = template.params(provider_arn);
    let (status, body) = call(
        router,
        "CreateWorkloadIdentityTemplate",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the template create to be served, got {status} with body {body}"
    );
    body
}

/// Read the template at `arn`.
async fn read_template(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityTemplateArn", arn)];
    call(
        router,
        "GetWorkloadIdentityTemplate",
        &borrowed(&params),
    )
    .await
}

/// Delete the template at `arn`.
async fn delete_template(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityTemplateArn", arn)];
    call(
        router,
        "DeleteWorkloadIdentityTemplate",
        &borrowed(&params),
    )
    .await
}

/// Read the provider at `arn`.
async fn read_provider(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityProviderArn", arn)];
    call(
        router,
        "GetWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await
}

/// Submit the delete of the provider at `arn`.
async fn delete_provider(router: &MultiServiceRouter, arn: &str) -> (u16, String) {
    let params = vec![param("WorkloadIdentityProviderArn", arn)];
    call(
        router,
        "DeleteWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await
}

// ---------------------------------------------------------------------------
// What a subordinate template does to its provider's delete
// ---------------------------------------------------------------------------

/// RULE: a provider that still has subordinate workload identity templates is not deleted —
/// the delete is refused `DeleteConflict` (HTTP 409) with IAM's fixed sentence, records no
/// deletion and leaves both the provider and its templates exactly as they were. The delete is
/// served only once the LAST template referencing it is gone.
///
/// The rows differ in how many templates reference the provider, which is what the rule
/// generalises over: one, two and three.
#[tokio::test]
async fn a_provider_with_subordinate_templates_cannot_be_deleted() {
    for count in 1..=TEMPLATES.len() {
        let case = format!("{count} subordinate template(s)");
        let router = router();
        let provider = create_provider(
            &router,
            &case,
            &format!("Issuer{count}"),
            &format!("issuer{count}.example.com"),
        )
        .await;

        let mut held: Vec<String> = Vec::new();
        for template in &TEMPLATES[..count] {
            create_template(&router, &case, &provider, template).await;
            held.push(template_arn(account_id(), template.name));
        }

        // Every delete of the provider is refused while ANY template references it, so the
        // refusal is a property of the reference rather than of the first template created.
        while let Some(remaining) = held.pop() {
            let (status, body) = delete_provider(&router, &provider).await;
            assert_eq!(
                status, DELETE_CONFLICT_STATUS,
                "case {case:?}: expected HTTP {DELETE_CONFLICT_STATUS} while {} template(s) \
                 still reference the provider, got {status} with body {body}",
                held.len() + 1
            );
            assert_eq!(
                error_code(&body),
                DELETE_CONFLICT_CODE,
                "case {case:?}: expected the code {DELETE_CONFLICT_CODE:?}, got {body}"
            );
            assert_eq!(
                element(&body, "Message"),
                DELETE_CONFLICT_MESSAGE,
                "case {case:?}: expected IAM's fixed delete-conflict sentence, got {body}"
            );
            assert!(
                !body.contains("DeletionTaskId"),
                "case {case:?}: a refused delete must record no deletion, got {body}"
            );

            // The provider the refusal was about is untouched, and so is the template that
            // blocked it.
            let (status, body) = read_provider(&router, &provider).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the refused delete to leave the provider, got \
                 {status}: {body}"
            );
            let (status, body) = read_template(&router, &remaining).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the refused delete to leave the template, got \
                 {status}: {body}"
            );

            // Delete the template this round, which is what clears its reference.
            let (status, body) = delete_template(&router, &remaining).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the template delete to be served, got {status}: {body}"
            );
            assert_eq!(
                element(&body, "Status"),
                "SUCCEEDED",
                "case {case:?}: expected the synchronous deletion's only status, got {body}"
            );
            assert_eq!(
                element(&body, "WorkloadIdentityTemplateArn"),
                remaining,
                "case {case:?}: expected the delete to name the template it forgot, got {body}"
            );
        }

        // Nothing references the provider any more, so its delete is served and hands back the
        // token a caller polls the deletion by.
        let (status, body) = delete_provider(&router, &provider).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete of a provider nothing references to be served, \
             got {status} with body {body}"
        );
        assert!(
            !element(&body, "DeletionTaskId").is_empty(),
            "case {case:?}: expected the submit to answer a deletion token, got {body}"
        );
    }
}

/// RULE: the refusal is read from the reference a template HOLDS, so templates under one
/// provider do not block the delete of another — a provider nothing references is deleted even
/// while the account holds templates of its own.
#[tokio::test]
async fn templates_of_another_provider_do_not_block_a_delete() {
    let router = router();
    let referenced = create_provider(&router, "the referenced provider", "Referenced", "ref.example.com")
        .await;
    let untouched = create_provider(&router, "the untouched provider", "Untouched", "free.example.com")
        .await;
    for template in TEMPLATES {
        create_template(&router, "the referenced provider", &referenced, template).await;
    }

    let (status, body) = delete_provider(&router, &untouched).await;
    assert_eq!(
        status, 200,
        "expected the provider no template references to be deleted, got {status}: {body}"
    );

    // And the provider the templates DO reference is still refused.
    let (status, body) = delete_provider(&router, &referenced).await;
    assert_eq!(
        status, DELETE_CONFLICT_STATUS,
        "expected the referenced provider's delete to stay refused, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        DELETE_CONFLICT_CODE,
        "expected the code {DELETE_CONFLICT_CODE:?}, got {body}"
    );
}

// ---------------------------------------------------------------------------
// The template the reference belongs to
// ---------------------------------------------------------------------------

/// RULE: a created template is PERSISTED — its own read reports the ARN, the id, the provider
/// it was created under, the resolved scope and every optional member exactly as the create
/// stored them, and the create's response reports the same record.
#[tokio::test]
async fn a_template_reads_back_as_it_was_created() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "ReadBack", "readback.example.com")
        .await;
    let mut minted: Vec<String> = Vec::new();

    for template in TEMPLATES {
        let case = template.name;
        let created = create_template(&router, case, &provider, template).await;
        let arn = template_arn(account_id(), template.name);
        assert_eq!(
            element(&created, "Arn"),
            arn,
            "case {case:?}: expected the template's own ARN, got {created}"
        );
        let template_id = element(&created, "TemplateId");
        assert!(
            template_id.starts_with(ACCOUNT_TEMPLATE_ID_PREFIX),
            "case {case:?}: expected an account-scoped template id, got {template_id:?}"
        );
        // `idType` is modelled len 16..128
        // (`smithy_query(query="operation", operation="CreateWorkloadIdentityTemplate")`).
        assert!(
            (16..=128).contains(&template_id.chars().count()),
            "case {case:?}: expected an id of 16..128 characters, got {template_id:?}"
        );
        assert!(
            !minted.contains(&template_id),
            "case {case:?}: every template must carry an id of its own, got the held \
             {template_id:?}"
        );
        minted.push(template_id.clone());
        assert_eq!(
            optional(&created, "AttestationPolicy").as_deref(),
            template.attestation_policy,
            "case {case:?}: expected the policy set by the call to be echoed, got {created}"
        );

        let (status, read) = read_template(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created template to read back, got {status}: {read}"
        );
        for (member, expected) in [
            ("Arn", arn.clone()),
            ("TemplateId", template_id),
            ("Name", template.name.to_string()),
            (
                "WorkloadIdentityProviderArn",
                provider.clone(),
            ),
            // "The resolved scope, so you learn which scope applied even when you omitted the
            // parameter" (`$ResourceScope`) — every row omits it, so ACCOUNT is the answer.
            ("ResourceScope", "ACCOUNT".to_string()),
            ("PathPattern", template.path_pattern.to_string()),
        ] {
            assert_eq!(
                element(&read, member),
                expected,
                "case {case:?}: expected <{member}> to report {expected:?}, got {read}"
            );
        }
        assert_eq!(
            optional(&read, "PathPrefix").as_deref(),
            template.path_prefix,
            "case {case:?}: expected the namespace the create supplied, got {read}"
        );
        // A description the create supplied is reported as it stands; a template created
        // without one is reported carrying the empty description rather than a description a
        // reader cannot tell it read at all.
        assert_eq!(
            optional(&read, "Description").unwrap_or_default(),
            template.description.unwrap_or_default(),
            "case {case:?}: expected the description the create supplied, got {read}"
        );
        for (key, value) in template.tags {
            assert!(
                read.contains(&format!("<Key>{key}</Key>"))
                    && read.contains(&format!("<Value>{value}</Value>")),
                "case {case:?}: expected the tag {key}={value} to be reported, got {read}"
            );
        }
        // The attestation policy has a reader of its own
        // (`GetWorkloadIdentityTemplateAttestationPolicy`) and is no member of this response.
        assert_eq!(
            optional(&read, "AttestationPolicy"),
            None,
            "case {case:?}: the template read models no AttestationPolicy member, got {read}"
        );
    }
}

/// RULE: the delete forgets the template its ARN named, so the read of that ARN reports no
/// template and the name is free — and a template created under the freed name is a NEW
/// template, which keeps the ARN but carries an id of its own.
#[tokio::test]
async fn a_deleted_template_is_forgotten_and_its_name_mints_a_new_template() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "Recreate", "recreate.example.com")
        .await;

    for template in TEMPLATES {
        let case = template.name;
        let arn = template_arn(account_id(), template.name);
        let created = create_template(&router, case, &provider, template).await;
        let held_id = element(&created, "TemplateId");

        let (status, body) = delete_template(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to be served, got {status}: {body}"
        );

        let (status, body) = read_template(&router, &arn).await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?}: expected the deleted template to be gone, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );

        let created = create_template(&router, case, &provider, template).await;
        assert_eq!(
            element(&created, "Arn"),
            arn,
            "case {case:?}: expected the recreated template to keep the ARN, got {created}"
        );
        assert_ne!(
            element(&created, "TemplateId"),
            held_id,
            "case {case:?}: expected the recreated template to get a new identifier, got \
             {created}"
        );
        // Leave nothing behind for the next row.
        delete_template(&router, &arn).await;
    }
}

// ---------------------------------------------------------------------------
// Requests nothing can be created or deleted for
// ---------------------------------------------------------------------------

/// RULE: a create whose `WorkloadIdentityProviderArn` names no provider, and a delete or read
/// whose ARN names no template, are refused `NoSuchEntity` (HTTP 404) with nothing created and
/// nothing forgotten.
#[tokio::test]
async fn a_request_naming_nothing_the_account_holds_is_refused() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "Absent", "absent.example.com")
        .await;
    let held = &TEMPLATES[0];
    create_template(&router, "the held template", &provider, held).await;
    let held_arn = template_arn(account_id(), held.name);

    // Rows: the provider ARNs a create can name that resolve to no provider — a name nothing
    // is held under, another collection's ARN, and an ARN of another IAM resource type.
    let absent_providers = [
        (
            "a provider name nothing is held under",
            provider_arn(account_id(), "Nothing"),
        ),
        (
            "another collection's provider ARN",
            provider_arn("o-a1b2c3d4e5", "Absent"),
        ),
        (
            "an ARN of another resource type",
            format!("arn:aws:iam::{}:saml-provider/Absent", account_id()),
        ),
    ];
    for (case, arn) in &absent_providers {
        let params = held.params(arn);
        let (status, body) = call(
            &router,
            "CreateWorkloadIdentityTemplate",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, NO_SUCH_ENTITY_STATUS,
            "case {case:?}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            NO_SUCH_ENTITY_CODE,
            "case {case:?}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
        );
    }

    // Rows: the template ARNs a delete or a read can name that resolve to no template.
    let absent_templates = [
        (
            "a template name nothing is held under",
            template_arn(account_id(), "Nothing"),
        ),
        (
            "another collection's template ARN",
            template_arn("o-a1b2c3d4e5", held.name),
        ),
        (
            "the held name in another case",
            template_arn(account_id(), &held.name.to_lowercase()),
        ),
    ];
    for (case, arn) in &absent_templates {
        for action in ["GetWorkloadIdentityTemplate", "DeleteWorkloadIdentityTemplate"] {
            let params = vec![param("WorkloadIdentityTemplateArn", arn)];
            let (status, body) = call(&router, action, &borrowed(&params)).await;
            assert_eq!(
                status, NO_SUCH_ENTITY_STATUS,
                "case {case:?} on {action}: expected HTTP {NO_SUCH_ENTITY_STATUS}, got {status} \
                 with body {body}"
            );
            assert_eq!(
                error_code(&body),
                NO_SUCH_ENTITY_CODE,
                "case {case:?} on {action}: expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
            );
        }
    }

    // The template the collection does hold survived every refusal, so the rows above were
    // refused for naming nothing rather than because nothing is served.
    let (status, body) = read_template(&router, &held_arn).await;
    assert_eq!(
        status, 200,
        "expected the held template to survive every refused request, got {status}: {body}"
    );
}

/// RULE: the name is the template's identity within its collection, so a second create under a
/// name the collection already holds is refused `EntityAlreadyExists` (HTTP 409) and the held
/// template is left as it was — whichever provider the second create names.
#[tokio::test]
async fn a_create_under_a_held_name_is_refused() {
    let router = router();
    let first = create_provider(&router, "the first provider", "First", "first.example.com").await;
    let second = create_provider(&router, "the second provider", "Second", "second.example.com")
        .await;
    let held = &TEMPLATES[0];
    let created = create_template(&router, "the held template", &first, held).await;
    let held_id = element(&created, "TemplateId");
    let held_arn = template_arn(account_id(), held.name);

    // Rows: the same name created again under the SAME provider, and under another one.
    for (case, provider) in [("the same provider", &first), ("another provider", &second)] {
        let params = held.params(provider);
        let (status, body) = call(
            &router,
            "CreateWorkloadIdentityTemplate",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, ENTITY_ALREADY_EXISTS_STATUS,
            "case {case:?}: expected HTTP {ENTITY_ALREADY_EXISTS_STATUS}, got {status} with body \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            ENTITY_ALREADY_EXISTS_CODE,
            "case {case:?}: expected the code {ENTITY_ALREADY_EXISTS_CODE:?}, got {body}"
        );
    }

    let (status, body) = read_template(&router, &held_arn).await;
    assert_eq!(
        status, 200,
        "expected the held template to survive the refused creates, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "TemplateId"),
        held_id,
        "expected the held template to be untouched, got {body}"
    );
    assert_eq!(
        element(&body, "WorkloadIdentityProviderArn"),
        first,
        "expected the held template to still reference the provider it was created under, got \
         {body}"
    );
}

/// RULE: the two modes of the create are mutually exclusive — "TemplateDefinition is required
/// in template definition mode and forbidden in direct authoring mode. Name,
/// WorkloadIdentityProviderArn and PathPattern are required in direct authoring mode and
/// forbidden in template definition mode" — so a request that mixes them, or that omits a
/// member its mode requires, is refused `InvalidInput` (HTTP 400) and nothing is created.
#[tokio::test]
async fn a_create_whose_members_do_not_fit_one_mode_is_refused() {
    let router = router();
    let provider = create_provider(&router, "the fixture provider", "Modes", "modes.example.com")
        .await;
    let definition_arn =
        "arn:aws:iam::aws:workload-identity-template-definition/AmazonEKSWorkloads".to_string();
    let pattern = TEMPLATES[1].path_pattern;

    // Rows: each member direct authoring mode requires, omitted in turn, and each member
    // template definition mode forbids, supplied beside the definition in turn.
    let rows: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "no Name",
            vec![
                param("WorkloadIdentityProviderArn", &provider),
                param("PathPattern", pattern),
            ],
        ),
        (
            "no WorkloadIdentityProviderArn",
            vec![param("Name", "Orphan"), param("PathPattern", pattern)],
        ),
        (
            "no PathPattern",
            vec![
                param("Name", "Patternless"),
                param("WorkloadIdentityProviderArn", &provider),
            ],
        ),
        (
            "no member at all",
            vec![param("Description", "nothing to author from")],
        ),
        (
            "a definition beside a Name",
            vec![
                param("TemplateDefinition.TemplateDefinitionArn", &definition_arn),
                param("Name", "Mixed"),
            ],
        ),
        (
            "a definition beside a PathPattern",
            vec![
                param("TemplateDefinition.TemplateDefinitionArn", &definition_arn),
                param("PathPattern", pattern),
            ],
        ),
        (
            "a definition beside a PathPrefix",
            vec![
                param("TemplateDefinition.TemplateDefinitionArn", &definition_arn),
                param("PathPrefix", "payments"),
            ],
        ),
        (
            "a definition beside a ResourceScope",
            vec![
                param("TemplateDefinition.TemplateDefinitionArn", &definition_arn),
                param("ResourceScope", "ACCOUNT"),
            ],
        ),
    ];
    for (case, params) in &rows {
        let (status, body) = call(
            &router,
            "CreateWorkloadIdentityTemplate",
            &borrowed(params),
        )
        .await;
        assert_eq!(
            status, INVALID_INPUT_STATUS,
            "case {case:?}: expected HTTP {INVALID_INPUT_STATUS}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_INPUT_CODE,
            "case {case:?}: expected the code {INVALID_INPUT_CODE:?}, got {body}"
        );
    }

    // And a create in template definition mode names a service-owned definition this emulator
    // publishes none of, so the ARN it carries resolves to nothing at all.
    let params = vec![param(
        "TemplateDefinition.TemplateDefinitionArn",
        &definition_arn,
    )];
    let (status, body) = call(
        &router,
        "CreateWorkloadIdentityTemplate",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, NO_SUCH_ENTITY_STATUS,
        "expected HTTP {NO_SUCH_ENTITY_STATUS} for a definition nothing publishes, got {status} \
         with body {body}"
    );
    assert_eq!(
        error_code(&body),
        NO_SUCH_ENTITY_CODE,
        "expected the code {NO_SUCH_ENTITY_CODE:?}, got {body}"
    );

    // Nothing the refused creates named was created, so the provider's own delete is served.
    let (status, body) = delete_provider(&router, &provider).await;
    assert_eq!(
        status, 200,
        "expected no template to have been created by a refused create, got {status}: {body}"
    );
}
