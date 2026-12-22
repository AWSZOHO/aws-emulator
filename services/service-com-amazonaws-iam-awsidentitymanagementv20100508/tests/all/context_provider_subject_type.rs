// SPDX-License-Identifier: CC0-1.0

//! How the two SUBJECT TYPE members of a trusted identity propagation context provider read
//! together, end to end over the awsQuery wire.
//!
//! RULE: a context provider derives the subject type of the trusted context it injects from
//! exactly one place — "this parameter is optional and is mutually exclusive with
//! `SubjectTypeSourceKey`. Specify either `SubjectTypeValue` or `SubjectTypeSourceKey`, but
//! not both" (`ContextProvider$SubjectTypeValue`, and the same sentence on
//! `ContextProvider$SubjectTypeSourceKey`; `smithy_query(query="shape",
//! shape="ContextProvider")`). A configuration naming both is refused as an invalid input
//! parameter — HTTP 400, the awsQuery code `InvalidInput`, the one sentence naming the setting
//! and its two forms — and nothing is written: no provider is created, and a provider under
//! update keeps the configuration it held. A configuration naming one of them, neither, or the
//! EMPTY
//! static value beside a source key ("an empty value indicates that no static subject type is
//! set", `subjectTypeValueType`) names one derivation rather than two, so it is served and
//! reads back as it was supplied.
//!
//! No single request is the specification, so this is a TABLE whose rows differ along how the
//! configuration names its subject type (both ways, each way alone, neither, the empty static
//! value beside a key) and along which operation takes it: `CreateSAMLProvider`,
//! `CreateOpenIDConnectProvider` and `UpdateSAMLProvider`. The reading of a supplied
//! configuration is shared by `UpdateOpenIDConnectProvider` too, whose own suite is
//! `tests/all/open_id_connect_provider_context_updates.rs`. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and the SAML
//! fixtures are `tests/all/saml_providers.rs`'s.

use smithy_server_runtime::MultiServiceRouter;

use crate::open_id_connect_providers::expected_arn as expected_open_id_connect_arn;
use crate::role_lifecycle::{borrowed, optional, param};
use crate::saml_provider_listing::split_element;
use crate::saml_providers::{MetadataForm, expected_arn as expected_saml_arn, metadata_document};
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The one member a context provider must carry (`ContextProvider$SubjectSourceKey`), which
/// every row supplies so that what the rows differ along is the subject TYPE alone.
const SUBJECT_SOURCE_KEY: &str = "sub";

/// The sentence a configuration naming its subject type both ways must be refused with.
/// Written out here rather than read from the implementation's constant: what this suite pins
/// is the wording IAM answers for that pair, so a changed constant has to fail here rather
/// than agree with itself.
const CONFLICT_MESSAGE: &str = "SubjectType must have exactly one of Value or SourceKey, not both.";

/// One subject-type configuration a row supplies, and whether the service must refuse it.
struct SubjectTypeCase {
    case: &'static str,
    /// `ContextProvider$SubjectTypeValue`, the static subject type, where the row names one.
    subject_type_value: Option<&'static str>,
    /// `ContextProvider$SubjectTypeSourceKey`, the key the subject type is read from.
    subject_type_source_key: Option<&'static str>,
    /// Whether the configuration asks for the subject type both ways, which is the refusal.
    refused: bool,
}

/// Rows spanning how a configuration can name its subject type: not at all, each way alone,
/// the empty static value beside a key, and both ways at once — the last twice over, so the
/// refusal cannot be keyed to one spelling of either value.
const CASES: &[SubjectTypeCase] = &[
    SubjectTypeCase {
        case: "neither member",
        subject_type_value: None,
        subject_type_source_key: None,
        refused: false,
    },
    SubjectTypeCase {
        case: "a static subject type alone",
        subject_type_value: Some("user"),
        subject_type_source_key: None,
        refused: false,
    },
    SubjectTypeCase {
        case: "a subject type source key alone",
        subject_type_value: None,
        subject_type_source_key: Some("principal_type"),
        refused: false,
    },
    SubjectTypeCase {
        case: "an empty static subject type beside a source key",
        subject_type_value: Some(""),
        subject_type_source_key: Some("principal_type"),
        refused: false,
    },
    SubjectTypeCase {
        case: "both, a one-word static type",
        subject_type_value: Some("workload"),
        subject_type_source_key: Some("principal_type"),
        refused: true,
    },
    SubjectTypeCase {
        case: "both, a single-character static type and key",
        subject_type_value: Some("u"),
        subject_type_source_key: Some("t"),
        refused: true,
    },
];

/// The configuration a provider under update already holds, so a refused update is visible as
/// one that moved nothing.
const HELD: SubjectTypeCase = SubjectTypeCase {
    case: "the configuration the create associated",
    subject_type_value: None,
    subject_type_source_key: Some("held_type_key"),
    refused: false,
};

impl SubjectTypeCase {
    /// The request parameters carrying this configuration, as awsQuery spells a nested
    /// structure.
    fn params(&self) -> Vec<(String, String)> {
        let mut params = vec![param("ContextProvider.SubjectSourceKey", SUBJECT_SOURCE_KEY)];
        if let Some(value) = self.subject_type_value {
            params.push(param("ContextProvider.SubjectTypeValue", value));
        }
        if let Some(key) = self.subject_type_source_key {
            params.push(param("ContextProvider.SubjectTypeSourceKey", key));
        }
        params
    }

    /// Assert that `read` — a provider's own read — reports exactly this configuration.
    fn assert_reported(&self, case: &str, read: &str) {
        let Some((reported, _)) = split_element(read, "ContextProvider") else {
            panic!("case {case:?}: the read must carry a ContextProvider, got {read}");
        };
        assert_eq!(
            element(reported, "SubjectSourceKey"),
            SUBJECT_SOURCE_KEY,
            "case {case:?}: the read must report the subject source key, got {reported}"
        );
        match self.subject_type_value {
            // An empty static value is reported as the empty text whether the envelope
            // carries the member or leaves it out, which is why this reads through the
            // default rather than comparing the option itself.
            Some(value) => assert_eq!(
                optional(reported, "SubjectTypeValue").unwrap_or_default(),
                value,
                "case {case:?}: the read must report the static subject type, got {reported}"
            ),
            None => assert!(
                optional(reported, "SubjectTypeValue").is_none(),
                "case {case:?}: a configuration naming no static subject type must report \
                 none, got {reported}"
            ),
        }
        assert_eq!(
            optional(reported, "SubjectTypeSourceKey").as_deref(),
            self.subject_type_source_key,
            "case {case:?}: the read must report the subject type source key, got {reported}"
        );
    }
}

/// What a refused configuration must be answered with: the status, the modelled awsQuery code
/// and the sentence naming the two members.
fn assert_refusal(case: &str, status: u16, body: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: naming the subject type both ways must be refused, got {status}: {body}"
    );
    assert_eq!(
        error_code(body),
        "InvalidInput",
        "case {case:?}: expected the modelled awsQuery code, got {body}"
    );
    assert_eq!(
        element(body, "Message"),
        CONFLICT_MESSAGE,
        "case {case:?}: expected the sentence naming both members, got {body}"
    );
}

/// The friendly name row `row`'s SAML provider is created under.
fn saml_provider_name(row: usize) -> String {
    format!("Federation{row}")
}

/// Register a SAML provider carrying `configuration`, answering the call's own status and
/// body.
async fn create_saml_provider(
    router: &MultiServiceRouter,
    row: usize,
    configuration: &SubjectTypeCase,
) -> (u16, String) {
    let name = saml_provider_name(row);
    let document = metadata_document(
        MetadataForm::Entity,
        &format!("https://idp{row}.example.com/saml"),
        None,
    );
    let mut params = vec![
        param("Name", &name),
        param("SAMLMetadataDocument", &document),
    ];
    params.extend(configuration.params());
    call(router, "CreateSAMLProvider", &borrowed(&params)).await
}

/// The read of the SAML provider named by `arn`.
async fn read_saml_provider(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (status, body) = call(router, "GetSAMLProvider", &[("SAMLProviderArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetSAMLProvider must succeed, got {status}: {body}"
    );
    body
}

/// RULE, on the create of a SAML provider: a configuration naming the subject type both ways
/// is refused and no provider is created; every other configuration is stored and read back.
#[tokio::test]
async fn the_create_of_a_saml_provider_takes_one_subject_type_derivation() {
    let router = router();

    for (position, configuration) in CASES.iter().enumerate() {
        let row = position + 1;
        let case = configuration.case;
        let (status, body) = create_saml_provider(&router, row, configuration).await;

        if configuration.refused {
            assert_refusal(case, status, &body);
            let (status, listed) = call(&router, "ListSAMLProviders", &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListSAMLProviders must succeed, got {status}: {listed}"
            );
            assert!(
                !elements(&listed, "Arn").contains(&expected_saml_arn(&saml_provider_name(row))),
                "case {case:?}: a refused create must leave no provider behind, got {listed}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: CreateSAMLProvider must succeed, got {status}: {body}"
        );
        let arn = element(&body, "SAMLProviderArn");
        let read = read_saml_provider(&router, case, &arn).await;
        configuration.assert_reported(case, &read);
    }
}

/// RULE, on the create of an OIDC provider: the same reading of the same pair, since the
/// configuration is the same shape whichever kind of provider takes it.
#[tokio::test]
async fn the_create_of_an_open_id_connect_provider_takes_one_subject_type_derivation() {
    let router = router();

    for (position, configuration) in CASES.iter().enumerate() {
        let row = position + 1;
        let case = configuration.case;
        let url = format!("https://oidc{row}.example.com/issuer");
        let mut params = vec![param("Url", &url)];
        params.extend(configuration.params());
        let (status, body) =
            call(&router, "CreateOpenIDConnectProvider", &borrowed(&params)).await;

        if configuration.refused {
            assert_refusal(case, status, &body);
            let (status, listed) = call(&router, "ListOpenIDConnectProviders", &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListOpenIDConnectProviders must succeed, got {status}: {listed}"
            );
            assert!(
                !elements(&listed, "Arn").contains(&expected_open_id_connect_arn(&url)),
                "case {case:?}: a refused create must leave no provider behind, got {listed}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: CreateOpenIDConnectProvider must succeed, got {status}: {body}"
        );
        let arn = element(&body, "OpenIDConnectProviderArn");
        let (status, read) = call(
            &router,
            "GetOpenIDConnectProvider",
            &[("OpenIDConnectProviderArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetOpenIDConnectProvider must succeed, got {status}: {read}"
        );
        configuration.assert_reported(case, &read);
    }
}

/// RULE, on the update of a SAML provider: a replacement configuration naming the subject type
/// both ways is refused and the provider keeps the configuration it held; every other
/// replacement is stored and read back.
#[tokio::test]
async fn an_update_takes_one_subject_type_derivation_and_refuses_two() {
    let router = router();

    for (position, configuration) in CASES.iter().enumerate() {
        // Each row updates a provider of its own, created with the held configuration, so the
        // "nothing moved" assertion reads against a known starting point rather than against
        // whatever the previous row left behind.
        let row = position + 1;
        let case = configuration.case;
        let (status, created) = create_saml_provider(&router, row, &HELD).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the provider under update must be created, got {status}: {created}"
        );
        let arn = element(&created, "SAMLProviderArn");

        let mut params = vec![param("SAMLProviderArn", &arn)];
        params.extend(configuration.params());
        let (status, body) = call(&router, "UpdateSAMLProvider", &borrowed(&params)).await;

        if configuration.refused {
            assert_refusal(case, status, &body);
            let read = read_saml_provider(&router, case, &arn).await;
            HELD.assert_reported(case, &read);
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: UpdateSAMLProvider must succeed, got {status}: {body}"
        );
        let read = read_saml_provider(&router, case, &arn).await;
        configuration.assert_reported(case, &read);
    }
}
