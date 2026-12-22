// SPDX-License-Identifier: CC0-1.0

//! `UpdateOpenIDConnectProvider`, end to end over the awsQuery wire and read back through
//! `GetOpenIDConnectProvider` and `ListOpenIDConnectProviders`.
//!
//! RULE: the update of an OIDC provider changes the two settings a provider holds beside the
//! issuer it was registered with — the trusted identity propagation CONTEXT PROVIDER and the
//! IAM Identity Center INSTANCE it is associated with — and each is taken as a value that
//! REPLACES what the provider held WHOLE beside a flag that CLEARS it:
//!
//! * a supplied value replaces the held one entirely (a mapping the new configuration omits is
//!   gone, never merged in), a removal flag leaves the provider holding none, a setting the
//!   request says nothing about keeps the value the provider already has, and removing what the
//!   provider does not hold is served;
//! * "for each configuration, provide either the new value or the corresponding Remove flag in
//!   a single request, but not both", and "a single request can change either the context
//!   provider or the IAM Identity Center association, but not both", and "to remove the context
//!   provider, first remove the IAM Identity Center association in a separate request" — each
//!   such request is refused HTTP 400 `InvalidInput` and moves nothing;
//! * a supplied configuration is read the way every operation taking one reads it: its key
//!   mappings are "how keys from the external identity provider's assertion or token are mapped
//!   into trusted context keys" (`ContextProvider`), so two mappings writing ONE trusted context
//!   key are refused as an invalid input parameter, whichever operation supplies them;
//! * the mapping list itself admits "from 0 to 10 mappings"
//!   (`ContextProvider$KeyDefinitionList`, `keyDefinitionListType` len 0..10), so a list past
//!   that bound is refused and nothing is written;
//! * a mapping that names no `TargetKey` writes the trusted context key its source is named by,
//!   which is the key the provider holds and every read of it reports;
//! * a provider carrying EITHER setting is one trusted identity propagation is configured for,
//!   which is what the listing's `IsTrustedIdentityPropagationEnabled` reports for it.
//!
//! An update never touches the provider's URL, client IDs or thumbprints ("thumbprints are
//! managed only by the `UpdateOpenIDConnectProviderThumbprint` operation"), its create date or
//! its tags, since the request carries no member for any of them.
//!
//! No single recorded request is the specification, so each suite is a TABLE whose rows differ
//! along what the rule generalises over: how the configuration derives its subject type, how
//! many mappings it carries and whether each names its target key explicitly, which of the two
//! settings the request moves and whether it supplies or removes it, how two mappings collide,
//! how long the mapping list is, and which operation the configuration was supplied to. The
//! awsQuery harness is the one `tests/all/user_lifecycle.rs` owns; the provider fixtures, the
//! configuration rows and the association assertion are
//! `tests/all/identity_provider_trusted_identity_propagation.rs`'s.

use smithy_server_runtime::MultiServiceRouter;

use crate::identity_provider_trusted_identity_propagation::{
    CONTEXT_PROVIDERS, ContextProviderCase, INSTANCE_ARN, OTHER_INSTANCE_ARN, Provider,
    assert_association,
};
use crate::open_id_connect_providers::{expected_arn as expected_open_id_connect_arn, list_members};
use crate::role_lifecycle::{borrowed, optional, param};
use crate::saml_provider_listing::split_element;
use crate::saml_providers::{MetadataForm, expected_arn as expected_saml_arn, metadata_document};
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The published maximum number of source-to-target mappings one configuration may carry:
/// "you can specify from 0 to 10 mappings" (`ContextProvider$KeyDefinitionList`), which is the
/// bound `keyDefinitionListType` declares (`smithy_query(query="shape",
/// shape="keyDefinitionListType")`: len 0..10).
const MAX_KEY_DEFINITIONS: usize = 10;

/// The sentences a refused request must carry, written out as literals rather than read from
/// the implementation's constants: what these suites pin is the wording IAM answers, so a
/// changed constant has to FAIL here rather than agree with itself. A request that both
/// supplies a setting and asks for its removal is a value IAM cannot accept, answered with that
/// class's own error code (`ValidationError`); the restrictions ON an update are answered with
/// the operation's modelled `InvalidInput`.
const CONTEXT_PROVIDER_CONTRADICTION: &str =
    "Cannot specify both RemoveContextProvider and ContextProvider in the same update request.";
const INSTANCE_CONTRADICTION: &str = "Cannot specify both RemoveIdentityCenterInstance and \
                                      IdentityCenterInstanceArn in the same update request.";
const ONE_GROUP_PER_REQUEST: &str = "A single request can change either the context provider or \
                                     the IAM Identity Center association, but not both.";
const REMOVAL_ORDER: &str = "To remove the context provider, first remove the IAM Identity \
                             Center association in a separate request.";

/// The sentence a configuration whose mappings write one trusted context key twice must be
/// refused with: FIXED text, naming neither the colliding key nor anything else of the request.
const DUPLICATE_CONTEXT_KEY: &str =
    "Duplicate target key found in session context provider key definition.";

/// One `UpdateOpenIDConnectProvider` call: the provider's ARN plus whatever the row asks for.
async fn update(
    router: &MultiServiceRouter,
    arn: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut params = vec![param("OpenIDConnectProviderArn", arn)];
    params.extend(extra.iter().cloned());
    call(router, "UpdateOpenIDConnectProvider", &borrowed(&params)).await
}

/// The `ContextProvider` element of a provider's read, or `None` when the provider carries no
/// configuration at all.
fn reported_configuration(read: &str) -> Option<&str> {
    split_element(read, "ContextProvider").map(|(reported, _)| reported)
}

/// What a refused request must be answered with: the status, the error code the refusal's own
/// class carries and the sentence it carries.
fn assert_refusal(case: &str, status: u16, body: &str, code: &str, message: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: the request must be refused, got {status}: {body}"
    );
    assert_eq!(
        error_code(body),
        code,
        "case {case:?}: expected the refusal's own awsQuery code, got {body}"
    );
    assert_eq!(
        element(body, "Message"),
        message,
        "case {case:?}: expected the refusal's own sentence, got {body}"
    );
}

/// The awsQuery code a value IAM cannot accept is refused with.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The awsQuery code this operation's modelled `InvalidInputException` renders.
const MODELLED_REFUSAL_CODE: &str = "InvalidInput";

// ---------------------------------------------------------------------------
// What the update does to the context provider
// ---------------------------------------------------------------------------

/// RULE: a supplied configuration replaces the held one WHOLE, and the removal flag leaves the
/// provider holding none — twice over, since removing what the provider no longer holds is
/// served. The provider's issuer, client IDs and thumbprints are not members of the request, so
/// no update moves them.
#[tokio::test]
async fn an_update_replaces_the_whole_context_provider_and_the_remove_flag_clears_it() {
    let router = router();
    let provider = Provider::OpenIdConnect;
    // The configuration every row's provider is created with: several mappings and a subject
    // type source key, so a replacement carrying fewer mappings is visible as a REPLACEMENT
    // rather than as a merge.
    let held = &CONTEXT_PROVIDERS[2];

    for (row, replacement) in CONTEXT_PROVIDERS.iter().enumerate() {
        let case = replacement.case;
        let arn = provider.create(&router, row, Some(held), None).await;

        let (status, body) = update(&router, &arn, &replacement.params("ContextProvider")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update must succeed, got {status}: {body}"
        );
        let read = provider.read(&router, &arn).await;
        let Some(reported) = reported_configuration(&read) else {
            panic!("case {case:?}: the read must carry a ContextProvider, got {read}");
        };
        replacement.assert_reported(case, reported);
        // The issuer the provider was registered under, and the thumbprint its create pinned,
        // are untouched by a call that carries no member for either.
        assert_eq!(
            element(&read, "Url"),
            format!("oidc{row}.example.com/issuer"),
            "case {case:?}: the update must leave the registered issuer alone, got {read}"
        );
        assert_eq!(
            list_members(&read, "ThumbprintList").len(),
            1,
            "case {case:?}: the update must leave the pinned thumbprint alone, got {read}"
        );
        assert_association(&router, provider, case, &arn, None).await;
        // The provider now carries a setting for trusted identity propagation, which is what
        // the listing's own flag reports — the context provider alone, with no instance
        // associated.
        let entry = provider.listed_entry(&router, &arn).await;
        assert_eq!(
            optional(&entry, "IsTrustedIdentityPropagationEnabled").as_deref(),
            Some("true"),
            "case {case:?}: a provider carrying a context provider must be listed as \
             propagating, got {entry}"
        );

        for attempt in ["the first removal", "the repeat removal"] {
            let (status, body) =
                update(&router, &arn, &[param("RemoveContextProvider", "true")]).await;
            assert_eq!(
                status, 200,
                "case {case:?}/{attempt}: the removal must be served, got {status}: {body}"
            );
            let read = provider.read(&router, &arn).await;
            assert!(
                reported_configuration(&read).is_none(),
                "case {case:?}/{attempt}: the removed configuration must be reported no more, \
                 got {read}"
            );
            // With neither setting left, the provider is listed as propagating no more.
            let entry = provider.listed_entry(&router, &arn).await;
            assert_eq!(
                optional(&entry, "IsTrustedIdentityPropagationEnabled").as_deref(),
                Some("false"),
                "case {case:?}/{attempt}: a provider carrying neither setting must be listed \
                 as not propagating, got {entry}"
            );
        }
    }
}

/// RULE, on the other setting: the instance a request supplies replaces the associated one, the
/// removal flag disassociates it, a repeat removal is served, and the listing's
/// `IsTrustedIdentityPropagationEnabled` follows the association at every step.
#[tokio::test]
async fn an_update_replaces_and_removes_the_identity_center_association() {
    let router = router();
    let provider = Provider::OpenIdConnect;
    let arn = provider.create(&router, 1, None, None).await;
    assert_association(&router, provider, "created bare", &arn, None).await;

    for (case, instance) in [
        ("the first association", INSTANCE_ARN),
        ("the replacement", OTHER_INSTANCE_ARN),
    ] {
        let (status, body) = update(&router, &arn, &[param("IdentityCenterInstanceArn", instance)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the association must succeed, got {status}: {body}"
        );
        assert_association(&router, provider, case, &arn, Some(instance)).await;
    }

    for attempt in ["the first removal", "the repeat removal"] {
        let (status, body) =
            update(&router, &arn, &[param("RemoveIdentityCenterInstance", "true")]).await;
        assert_eq!(
            status, 200,
            "case {attempt:?}: the removal must be served, got {status}: {body}"
        );
        assert_association(&router, provider, attempt, &arn, None).await;
    }
}

// ---------------------------------------------------------------------------
// The requests the documented restrictions refuse
// ---------------------------------------------------------------------------

/// One request a documented restriction refuses: what it asks for, and the sentence it must
/// be refused with.
struct RestrictionCase {
    case: &'static str,
    extra: Vec<(String, String)>,
    code: &'static str,
    message: &'static str,
}

/// RULE: a request that both supplies a setting and asks for its removal, one that moves both
/// settings at once, and one that removes the context provider while an instance is still
/// associated are each refused — and each leaves the provider exactly as it was. Rows span both
/// settings and both ways of asking about each.
#[tokio::test]
async fn the_documented_restrictions_refuse_a_request_and_move_nothing() {
    let router = router();
    let provider = Provider::OpenIdConnect;
    let held = &CONTEXT_PROVIDERS[1];
    let replacement = CONTEXT_PROVIDERS[2].params("ContextProvider");

    let mut supplied_and_removed = replacement.clone();
    supplied_and_removed.push(param("RemoveContextProvider", "true"));
    let mut context_and_instance = replacement.clone();
    context_and_instance.push(param("IdentityCenterInstanceArn", OTHER_INSTANCE_ARN));
    let mut context_and_disassociation = replacement.clone();
    context_and_disassociation.push(param("RemoveIdentityCenterInstance", "true"));

    let rows = [
        RestrictionCase {
            case: "the context provider supplied and removed",
            extra: supplied_and_removed,
            code: VALUE_REFUSAL_CODE,
            message: CONTEXT_PROVIDER_CONTRADICTION,
        },
        RestrictionCase {
            case: "the instance supplied and removed",
            extra: vec![
                param("IdentityCenterInstanceArn", OTHER_INSTANCE_ARN),
                param("RemoveIdentityCenterInstance", "true"),
            ],
            code: VALUE_REFUSAL_CODE,
            message: INSTANCE_CONTRADICTION,
        },
        RestrictionCase {
            case: "both settings supplied",
            extra: context_and_instance,
            code: MODELLED_REFUSAL_CODE,
            message: ONE_GROUP_PER_REQUEST,
        },
        RestrictionCase {
            case: "the context provider supplied and the instance removed",
            extra: context_and_disassociation,
            code: MODELLED_REFUSAL_CODE,
            message: ONE_GROUP_PER_REQUEST,
        },
        RestrictionCase {
            case: "the context provider removed and the instance supplied",
            extra: vec![
                param("RemoveContextProvider", "true"),
                param("IdentityCenterInstanceArn", OTHER_INSTANCE_ARN),
            ],
            code: MODELLED_REFUSAL_CODE,
            message: ONE_GROUP_PER_REQUEST,
        },
        RestrictionCase {
            case: "both settings removed",
            extra: vec![
                param("RemoveContextProvider", "true"),
                param("RemoveIdentityCenterInstance", "true"),
            ],
            code: MODELLED_REFUSAL_CODE,
            message: ONE_GROUP_PER_REQUEST,
        },
    ];

    for (row, restriction) in rows.iter().enumerate() {
        let case = restriction.case;
        // A provider of its own per row, carrying both settings, so "nothing moved" reads
        // against a known starting point.
        let arn = provider
            .create(&router, row, Some(held), Some(INSTANCE_ARN))
            .await;
        let (status, body) = update(&router, &arn, &restriction.extra).await;
        assert_refusal(case, status, &body, restriction.code, restriction.message);

        let read = provider.read(&router, &arn).await;
        let Some(reported) = reported_configuration(&read) else {
            panic!("case {case:?}: the held configuration must survive, got {read}");
        };
        held.assert_reported(case, reported);
        assert_association(&router, provider, case, &arn, Some(INSTANCE_ARN)).await;
    }

    // The order the documentation gives: while an instance is associated the context
    // provider's removal is refused; once the instance is disassociated, in its own request,
    // the same removal is served.
    let arn = provider
        .create(&router, rows.len(), Some(held), Some(INSTANCE_ARN))
        .await;
    let case = "the removal order";
    let (status, body) = update(&router, &arn, &[param("RemoveContextProvider", "true")]).await;
    assert_refusal(case, status, &body, MODELLED_REFUSAL_CODE, REMOVAL_ORDER);
    let read = provider.read(&router, &arn).await;
    assert!(
        reported_configuration(&read).is_some(),
        "case {case:?}: the configuration must survive the refusal, got {read}"
    );

    let (status, body) =
        update(&router, &arn, &[param("RemoveIdentityCenterInstance", "true")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the disassociation must be served, got {status}: {body}"
    );
    let (status, body) = update(&router, &arn, &[param("RemoveContextProvider", "true")]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the removal must then be served, got {status}: {body}"
    );
    let read = provider.read(&router, &arn).await;
    assert!(
        reported_configuration(&read).is_none(),
        "case {case:?}: both settings must be gone once each was removed in turn, got {read}"
    );
    assert_association(&router, provider, case, &arn, None).await;
}

// ---------------------------------------------------------------------------
// The mappings one configuration may carry
// ---------------------------------------------------------------------------

/// Where a context provider configuration can be supplied: the create and the update of either
/// kind of identity provider, which are the operations the model says take one
/// (`smithy_query(query="shape", shape="ContextProvider")`).
#[derive(Debug, Clone, Copy)]
enum Supplier {
    CreateOpenIdConnect,
    UpdateOpenIdConnect,
    CreateSaml,
    UpdateSaml,
}

/// What one supplier answered, and the provider the answer is about.
struct Supplied {
    status: u16,
    body: String,
    /// The ARN of the provider the configuration was supplied FOR, for a call that has one: an
    /// update always does, a create only when it was served.
    arn: Option<String>,
    /// The ARN a refused create must have left no provider under.
    expected_arn: String,
    /// Which read reports the provider, for the rows that read one back.
    provider: Provider,
}

impl Supplier {
    /// Every operation that takes a configuration, so one rule is checked at each.
    const ALL: &'static [Self] = &[
        Self::CreateOpenIdConnect,
        Self::UpdateOpenIdConnect,
        Self::CreateSaml,
        Self::UpdateSaml,
    ];

    /// Which kind of provider this operation configures.
    fn provider(self) -> Provider {
        match self {
            Self::CreateOpenIdConnect | Self::UpdateOpenIdConnect => Provider::OpenIdConnect,
            Self::CreateSaml | Self::UpdateSaml => Provider::Saml,
        }
    }

    /// Supply `configuration` through this operation, on a provider of row `row`. An update's
    /// provider is created first carrying `held`, so a refused update is visible as one that
    /// moved nothing.
    async fn supply(
        self,
        router: &MultiServiceRouter,
        row: usize,
        held: &ContextProviderCase,
        configuration: &ContextProviderCase,
    ) -> Supplied {
        // Each row addresses a provider of its own, named for the row, so the suites never
        // depend on what a previous row left behind.
        let url = format!("https://mapping{row}.example.org/issuer");
        let name = format!("Mapping{row}");
        let supplied = configuration.params("ContextProvider");
        // The ARN the provider this call is about carries, which is what a refused create must
        // have left no provider under.
        let expected_arn = match self.provider() {
            Provider::OpenIdConnect => expected_open_id_connect_arn(&url),
            Provider::Saml => expected_saml_arn(&name),
        };
        let (action, key, mut params) = match self {
            Self::CreateOpenIdConnect => (
                "CreateOpenIDConnectProvider",
                "OpenIDConnectProviderArn",
                vec![param("Url", &url)],
            ),
            Self::CreateSaml => (
                "CreateSAMLProvider",
                "SAMLProviderArn",
                vec![
                    param("Name", &name),
                    param(
                        "SAMLMetadataDocument",
                        &metadata_document(
                            MetadataForm::Entity,
                            &format!("https://idp{row}.example.com/saml"),
                            None,
                        ),
                    ),
                ],
            ),
            Self::UpdateOpenIdConnect | Self::UpdateSaml => {
                let provider = self.provider();
                let arn = provider.create(router, row, Some(held), None).await;
                let member = match provider {
                    Provider::OpenIdConnect => "OpenIDConnectProviderArn",
                    Provider::Saml => "SAMLProviderArn",
                };
                let action = match provider {
                    Provider::OpenIdConnect => "UpdateOpenIDConnectProvider",
                    Provider::Saml => "UpdateSAMLProvider",
                };
                let mut params = vec![param(member, &arn)];
                params.extend(supplied.iter().cloned());
                let (status, body) = call(router, action, &borrowed(&params)).await;
                return Supplied {
                    status,
                    body,
                    arn: Some(arn),
                    expected_arn,
                    provider,
                };
            }
        };
        params.extend(supplied.iter().cloned());
        let (status, body) = call(router, action, &borrowed(&params)).await;
        let arn = (status == 200).then(|| element(&body, key));
        Supplied {
            status,
            body,
            arn,
            expected_arn,
            provider: self.provider(),
        }
    }

    /// Whether a refused call left no provider behind (a create) or the held configuration
    /// untouched (an update).
    async fn assert_nothing_moved(
        self,
        router: &MultiServiceRouter,
        case: &str,
        held: &ContextProviderCase,
        answered: &Supplied,
    ) {
        match self {
            Self::CreateOpenIdConnect | Self::CreateSaml => {
                let action = match self.provider() {
                    Provider::OpenIdConnect => "ListOpenIDConnectProviders",
                    Provider::Saml => "ListSAMLProviders",
                };
                let (status, listed) = call(router, action, &[]).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: {action} must succeed, got {status}: {listed}"
                );
                assert!(
                    !elements(&listed, "Arn").contains(&answered.expected_arn),
                    "case {case:?}: a refused create must leave no provider behind, got {listed}"
                );
            }
            Self::UpdateOpenIdConnect | Self::UpdateSaml => {
                let arn = answered
                    .arn
                    .as_deref()
                    .expect("an update addresses a provider it created");
                let read = answered.provider.read(router, arn).await;
                let Some(reported) = reported_configuration(&read) else {
                    panic!("case {case:?}: the held configuration must survive, got {read}");
                };
                held.assert_reported(case, reported);
            }
        }
    }
}

/// One mapping list a row supplies, and whether writing it into trusted context is defined.
struct MappingCase {
    case: &'static str,
    /// `ContextProvider$KeyDefinitionList`, as `(SourceKey, TargetKey)` pairs.
    key_definitions: &'static [(&'static str, Option<&'static str>)],
    /// Whether two of those mappings write ONE trusted context key, which is the refusal.
    collides: bool,
}

/// Rows spanning how mappings can collide and how they can avoid colliding: distinct targets,
/// one source mapped into two different targets, two sources naming one target, a target
/// colliding with another mapping's implicit one (its own source key, since a mapping naming no
/// target writes the key of that name), two mappings naming neither target, and a collision at
/// the END of a full-length list.
const MAPPINGS: &[MappingCase] = &[
    MappingCase {
        case: "no mappings at all",
        key_definitions: &[],
        collides: false,
    },
    MappingCase {
        case: "distinct source and target keys",
        key_definitions: &[("groups", Some("aws:groups")), ("dept", Some("aws:dept"))],
        collides: false,
    },
    MappingCase {
        case: "one source key into two different target keys",
        key_definitions: &[("groups", Some("aws:groups")), ("groups", Some("aws:teams"))],
        collides: false,
    },
    MappingCase {
        case: "two source keys into one target key",
        key_definitions: &[("groups", Some("aws:groups")), ("teams", Some("aws:groups"))],
        collides: true,
    },
    MappingCase {
        case: "a target key colliding with another mapping's own source key",
        key_definitions: &[("team", None), ("dept", Some("team"))],
        collides: true,
    },
    MappingCase {
        case: "two mappings naming no target key at all",
        key_definitions: &[("team", None), ("team", None)],
        collides: true,
    },
    MappingCase {
        case: "a collision at the end of a full-length list",
        key_definitions: &[
            ("k1", Some("aws:k1")),
            ("k2", Some("aws:k2")),
            ("k3", Some("aws:k3")),
            ("k4", Some("aws:k4")),
            ("k5", Some("aws:k5")),
            ("k6", Some("aws:k6")),
            ("k7", Some("aws:k7")),
            ("k8", Some("aws:k8")),
            ("k9", Some("aws:k9")),
            ("k10", Some("aws:k1")),
        ],
        collides: true,
    },
];

/// RULE: two mappings that would write ONE trusted context key leave the injected context
/// undefined, so a configuration carrying them is refused as an invalid input parameter and
/// nothing is written — whichever operation the configuration was supplied to. A configuration
/// whose mappings each write a different key is served and reads back as supplied.
#[tokio::test]
async fn a_configuration_mapping_two_source_keys_into_one_context_key_is_refused() {
    let router = router();
    // The configuration a provider under update already holds, so a refused update is visible
    // as one that moved nothing.
    let held = &CONTEXT_PROVIDERS[1];

    let mut row = 0;
    for supplier in Supplier::ALL {
        for mapping in MAPPINGS {
            row += 1;
            let case = format!("{supplier:?}/{}", mapping.case);
            let configuration = ContextProviderCase {
                case: mapping.case,
                subject_source_key: "sub",
                subject_type_value: Some("user"),
                subject_type_source_key: None,
                key_definitions: mapping.key_definitions,
            };
            let answered = supplier.supply(&router, row, held, &configuration).await;

            if !mapping.collides {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: mappings that each write a different key must be served, \
                     got {}: {}",
                    answered.status, answered.body
                );
                let arn = answered
                    .arn
                    .as_deref()
                    .expect("a served call addresses a provider");
                let read = answered.provider.read(&router, arn).await;
                let Some(reported) = reported_configuration(&read) else {
                    panic!("case {case:?}: the read must carry a ContextProvider, got {read}");
                };
                configuration.assert_reported(&case, reported);
                continue;
            }

            assert_refusal(
                &case,
                answered.status,
                &answered.body,
                MODELLED_REFUSAL_CODE,
                DUPLICATE_CONTEXT_KEY,
            );
            supplier
                .assert_nothing_moved(&router, &case, held, &answered)
                .await;
        }
    }
}

/// RULE: "you can specify from 0 to 10 mappings", so a list at either published bound is served
/// and one past the maximum is refused with nothing written. Rows: the minimum, one, the
/// maximum, and one past it.
#[tokio::test]
async fn a_key_definition_list_past_the_published_bound_is_refused() {
    let router = router();
    let provider = Provider::OpenIdConnect;
    let held = &CONTEXT_PROVIDERS[1];

    for count in [0, 1, MAX_KEY_DEFINITIONS, MAX_KEY_DEFINITIONS + 1] {
        let case = format!("{count} mappings");
        let arn = provider.create(&router, count, Some(held), None).await;
        let mut extra = vec![param("ContextProvider.SubjectSourceKey", "sub")];
        for index in 0..count {
            let position = index + 1;
            extra.push(param(
                &format!("ContextProvider.KeyDefinitionList.member.{position}.SourceKey"),
                &format!("claim{index}"),
            ));
            extra.push(param(
                &format!("ContextProvider.KeyDefinitionList.member.{position}.TargetKey"),
                &format!("aws:claim{index}"),
            ));
        }
        let (status, body) = update(&router, &arn, &extra).await;

        if count > MAX_KEY_DEFINITIONS {
            assert_eq!(
                status, 400,
                "case {case:?}: a list past the published maximum must be refused, got \
                 {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationError",
                "case {case:?}: a value outside a modelled bound is the code IAM answers a \
                 value it cannot accept with, got {body}"
            );
            let read = provider.read(&router, &arn).await;
            let Some(reported) = reported_configuration(&read) else {
                panic!("case {case:?}: the held configuration must survive, got {read}");
            };
            held.assert_reported(&case, reported);
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: a list within the published bounds must be served, got {status}: \
             {body}"
        );
        let read = provider.read(&router, &arn).await;
        let Some(reported) = reported_configuration(&read) else {
            panic!("case {case:?}: the read must carry a ContextProvider, got {read}");
        };
        assert_eq!(
            elements(reported, "SourceKey").len(),
            count,
            "case {case:?}: the read must report every mapping the update supplied, got \
             {reported}"
        );
    }
}

// ---------------------------------------------------------------------------
// The provider the request addresses
// ---------------------------------------------------------------------------

/// RULE: the update addresses a provider by ARN, so an ARN the account holds no provider under
/// is the modelled `NoSuchEntity` (HTTP 404) in the wording every call naming a provider by ARN
/// uses, and a value that is not an ARN at all is `InvalidInput` (HTTP 400) — never an empty
/// success, and neither creates anything.
#[tokio::test]
async fn updating_a_provider_the_account_does_not_hold_is_refused() {
    let router = router();
    let unheld = expected_open_id_connect_arn("https://never-registered.example.org/issuer");

    let (status, body) = update(
        &router,
        &unheld,
        &[param("RemoveIdentityCenterInstance", "true")],
    )
    .await;
    assert_eq!(
        status, 404,
        "an ARN naming no held provider must be the modelled absence, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchEntity",
        "expected the modelled awsQuery code, got {body}"
    );
    assert_eq!(
        element(&body, "Message"),
        format!("OpenIDConnect Provider not found for arn {unheld}"),
        "expected the sentence every call naming a provider by ARN uses, got {body}"
    );

    // Rows: the values a caller reaches for that are not ARNs at all.
    for not_an_arn in [
        "oidc-provider/server.example.org",
        "server.example.org",
        "https://server.example.org",
        "",
    ] {
        let (status, body) = update(
            &router,
            not_an_arn,
            &[param("RemoveIdentityCenterInstance", "true")],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {not_an_arn:?}: a value that is not an ARN must be refused, got {status}: \
             {body}"
        );
    }

    let (status, listed) = call(&router, "ListOpenIDConnectProviders", &[]).await;
    assert_eq!(
        status, 200,
        "ListOpenIDConnectProviders must succeed, got {listed}"
    );
    assert!(
        elements(&listed, "Arn").is_empty(),
        "a refused update must create nothing, got {listed}"
    );
}
