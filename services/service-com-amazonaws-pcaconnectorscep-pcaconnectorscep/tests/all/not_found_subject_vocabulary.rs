// SPDX-License-Identifier: CC0-1.0

//! One 404 builder, one word: every `ResourceNotFoundException` this service answers opens its
//! sentence with the word it carries as `ResourceType`.
//!
//! The rule: that word is the TYPE of the resource the refusal identifies — the resource whose
//! identifier it carries as `ResourceId` ("The identifier of the Amazon Web Services resource",
//! smithy_query: doc shape ResourceNotFoundException member ResourceId) — and it is both the
//! subject of the `Message` and the value of `ResourceType`, so a client that parses the
//! sentence and one that branches on the field are told the same thing. Which word it is follows
//! from the missing RESOURCE alone, never from the call that reached it or from the parameter
//! the identifier arrived in:
//!
//! * a resource of THIS service is named by its kind, the domain that member's own doc states
//!   ("can be either `Connector` or `Challenge`", smithy_query: doc shape
//!   ResourceNotFoundException member ResourceType) — whether the call was addressed AT it (a
//!   read, which names its subject in its own path or query) or merely REFERENCED it (the create
//!   of a challenge, whose `ConnectorArn` names the connector the password hangs off);
//! * the certificate authority a `CertificateAuthorityArn` names belongs to Amazon Web Services
//!   Private CA rather than to this service, so it is named by the resource type that service's
//!   own ARNs spell it with (`CertificateAuthority`), no kind of this service covering it.
//!
//! Either way the word is a resource TYPE from a vocabulary of the owning service's own: never
//! the name of the request member the identifier arrived in, and never built from the request's
//! bytes. The rows below span both, over calls that address a resource and calls that reference
//! one, differing along the operation, the resource type, the HTTP binding the ARN arrives in
//! (request body, path label, query string), the Region and the resource ids.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, Answer};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

/// A Region that is NOT the emulator default, so nothing here passes by a hardcoded one.
const REGION: &str = "eu-central-1";

/// A second Region, so no row's expectation can be met by echoing one Region's values.
const OTHER_REGION: &str = "ap-southeast-2";

/// The canonical emulator account id every ARN of this service carries.
const ACCOUNT: &str = "000000000000";

/// The resource KINDS of this service, spelled from that member's own documentation
/// (smithy_query: doc shape ResourceNotFoundException member ResourceType — "The resource type,
/// which can be either `Connector` or `Challenge`") rather than read back out of the service, so
/// a change to either side is a failure rather than a tautology.
const KIND_CONNECTOR: &str = "Connector";
const KIND_CHALLENGE: &str = "Challenge";

/// The resource type of the one resource of ANOTHER service a call of this service can fail to
/// resolve: the certificate authority an `acm-pca` ARN names, as the `certificate-authority`
/// resource segment of that service's own ARNs spells it (smithy_query: shape
/// CertificateAuthorityArn, whose pattern is
/// `^arn:aws(-[a-z]+)*:acm-pca:…:certificate-authority\/…$`).
const TYPE_CERTIFICATE_AUTHORITY: &str = "CertificateAuthority";

/// The request MEMBERS that carry the ARNs these calls hand over, as the model spells them
/// (smithy_query: operations CreateConnector, CreateChallenge, GetChallengeMetadata). They are
/// parameter names, so no refusal may report one as a resource type.
const MEMBER_CERTIFICATE_AUTHORITY_ARN: &str = "CertificateAuthorityArn";
const MEMBER_CONNECTOR_ARN: &str = "ConnectorArn";
const MEMBER_CHALLENGE_ARN: &str = "ChallengeArn";

/// Every word a 404 of this service can be about: this service's two resource kinds and the
/// referenced certificate authority's own type. A refusal naming anything else is naming a word
/// no resource of this API is typed by.
const VOCABULARY: &[&str] = &[KIND_CONNECTOR, KIND_CHALLENGE, TYPE_CERTIFICATE_AUTHORITY];

/// The parameter names a refusal must never report as a resource type.
const MEMBER_NAMES: &[&str] = &[
    MEMBER_CERTIFICATE_AUTHORITY_ARN,
    MEMBER_CONNECTOR_ARN,
    MEMBER_CHALLENGE_ARN,
];

/// The sentence the rule requires, spelled here independently of the service's own helper.
fn expected_message(word: &str, resource_id: &str) -> String {
    format!("{word} was not found: {resource_id}.")
}

/// A private-CA ARN of exactly the form `CertificateAuthorityArn`'s own pattern requires.
fn ca_arn(region: &str, id: &str) -> String {
    format!("arn:aws:acm-pca:{region}:{ACCOUNT}:certificate-authority/{id}")
}

/// A connector ARN of exactly the form `ConnectorArn`'s own pattern requires.
fn connector_arn(region: &str, id: &str) -> String {
    format!("arn:aws:pca-connector-scep:{region}:{ACCOUNT}:connector/{id}")
}

/// A challenge ARN: its connector's ARN plus the challenge segment `ChallengeArn`'s own pattern
/// requires.
fn challenge_arn(region: &str, connector_id: &str, challenge_id: &str) -> String {
    format!(
        "{}/challenge/{challenge_id}",
        connector_arn(region, connector_id)
    )
}

/// An emulator holding this service AND Amazon Web Services Private CA over one shared engine,
/// which is what the assembled emulator mounts: `CreateConnector` resolves the CA its
/// `CertificateAuthorityArn` references against that service's own read, so the create's
/// unresolvable-reference case needs that service answering.
fn emulator_with_private_ca() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about this service's behaviour.
    router.set_request_authentication(false);
    router.register_service(scep::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_acmpca_acmprivateca::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Which service OWNS the resource a row's refusal is about, and so which vocabulary the word it
/// expects comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// The missing resource is one of this service's own, whichever way the call reached it.
    ThisService,
    /// The missing resource is Amazon Web Services Private CA's.
    PrivateCa,
}

/// Which operation a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// The create whose `CertificateAuthorityArn` references a private CA.
    CreateConnector,
    /// The create whose `ConnectorArn` references the connector a password hangs off.
    CreateChallenge,
    GetConnector,
    ListChallengeMetadata,
    GetChallengeMetadata,
    GetChallengePassword,
}

impl Call {
    /// One call of this operation, naming `arn` as the ARN it cannot resolve. The ARN reaches
    /// the service the way the model binds it: in the request body, as a path label, or as a
    /// query-string value.
    async fn send(self, router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
        let encoded = label(arn);
        match self {
            Self::CreateConnector => {
                harness::call(
                    router,
                    region,
                    "POST",
                    "/connectors",
                    Some(json!({ MEMBER_CERTIFICATE_AUTHORITY_ARN: arn })),
                )
                .await
            }
            Self::CreateChallenge => {
                harness::call(
                    router,
                    region,
                    "POST",
                    "/challenges",
                    Some(json!({ MEMBER_CONNECTOR_ARN: arn })),
                )
                .await
            }
            Self::GetConnector => {
                harness::call(router, region, "GET", &format!("/connectors/{encoded}"), None).await
            }
            Self::ListChallengeMetadata => {
                harness::call(
                    router,
                    region,
                    "GET",
                    &format!("/challengeMetadata?ConnectorArn={encoded}"),
                    None,
                )
                .await
            }
            Self::GetChallengeMetadata => {
                harness::call(
                    router,
                    region,
                    "GET",
                    &format!("/challengeMetadata/{encoded}"),
                    None,
                )
                .await
            }
            Self::GetChallengePassword => {
                harness::call(
                    router,
                    region,
                    "GET",
                    &format!("/challengePasswords/{encoded}"),
                    None,
                )
                .await
            }
        }
    }
}

/// One row: a call, the ARN it cannot resolve, the service that owns the resource that ARN names
/// and the one word the refusal therefore reports as its type.
#[derive(Debug)]
struct Row {
    case: &'static str,
    region: &'static str,
    call: Call,
    arn: String,
    owner: Owner,
    word: &'static str,
}

/// The table: both creates that resolve a reference, and a read of each resource kind over each
/// binding the ARN can arrive in. Every row names different ids, so no assertion can pass by
/// echoing one value.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create whose private CA reference names no certificate authority",
            region: REGION,
            call: Call::CreateConnector,
            arn: ca_arn(REGION, "11111111-2222-3333-4444-555555555555"),
            owner: Owner::PrivateCa,
            word: TYPE_CERTIFICATE_AUTHORITY,
        },
        Row {
            case: "the same create in another Region, naming another CA id",
            region: OTHER_REGION,
            call: Call::CreateConnector,
            arn: ca_arn(OTHER_REGION, "0123456f-89ab-cdef-0123-456789abcdef"),
            owner: Owner::PrivateCa,
            word: TYPE_CERTIFICATE_AUTHORITY,
        },
        Row {
            case: "a create whose connector reference names no connector",
            region: REGION,
            call: Call::CreateChallenge,
            arn: connector_arn(REGION, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
            owner: Owner::ThisService,
            word: KIND_CONNECTOR,
        },
        Row {
            case: "the same create in another Region, naming another connector id",
            region: OTHER_REGION,
            call: Call::CreateChallenge,
            arn: connector_arn(OTHER_REGION, "deadbeef-0000-1111-2222-333344445555"),
            owner: Owner::ThisService,
            word: KIND_CONNECTOR,
        },
        Row {
            case: "a read addressed at a connector that was never created",
            region: REGION,
            call: Call::GetConnector,
            arn: connector_arn(REGION, "99999999-8888-7777-6666-555544443333"),
            owner: Owner::ThisService,
            word: KIND_CONNECTOR,
        },
        Row {
            case: "a listing addressed at a connector, the ARN arriving in the query string",
            region: OTHER_REGION,
            call: Call::ListChallengeMetadata,
            arn: connector_arn(OTHER_REGION, "abcdef01-2345-6789-abcd-ef0123456789"),
            owner: Owner::ThisService,
            word: KIND_CONNECTOR,
        },
        Row {
            case: "a read addressed at a challenge under a connector that does not exist",
            region: REGION,
            call: Call::GetChallengeMetadata,
            arn: challenge_arn(
                REGION,
                "12345678-9abc-def0-1234-56789abcdef0",
                "87654321-cba9-0fed-4321-fedcba098765",
            ),
            owner: Owner::ThisService,
            word: KIND_CHALLENGE,
        },
        Row {
            case: "the password of another challenge, in another Region",
            region: OTHER_REGION,
            call: Call::GetChallengePassword,
            arn: challenge_arn(
                OTHER_REGION,
                "00000000-1111-2222-3333-444455556666",
                "66665555-4444-3333-2222-111100000000",
            ),
            owner: Owner::ThisService,
            word: KIND_CHALLENGE,
        },
    ]
}

/// Every operation that answers this error reports the SAME word in its sentence and in
/// `ResourceType`, and that word is the TYPE of the resource that was not found.
#[tokio::test]
async fn a_not_found_names_one_word_in_its_sentence_and_in_its_resource_type() {
    for row in rows() {
        let Row {
            case,
            region,
            call,
            arn,
            owner,
            word,
        } = row;
        // A fresh emulator per row, so the ARN under test names nothing because nothing was
        // created rather than because a previous row tore something down.
        let (router, _engine) = emulator_with_private_ca();
        let answer = call.send(&router, region, &arn).await;

        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled 404 from {call:?} for {arn:?}, got {} / {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.message(),
            expected_message(word, &arn),
            "case {case:?}: expected the not-found sentence naming {word:?}, got {:?}",
            answer.message()
        );
        assert_eq!(
            (
                answer.body["ResourceId"].as_str(),
                answer.body["ResourceType"].as_str()
            ),
            (Some(arn.as_str()), Some(word)),
            "case {case:?}: the refusal must carry the supplied ARN and the word {word:?} it is \
             about, got {:?}",
            answer.body
        );

        // The sentence and the field are one word, whichever way the call reached the resource
        // — the property that makes the two readings of a 404 agree.
        let resource_type = answer.text("ResourceType");
        let sentence_word = answer
            .message()
            .split(' ')
            .next()
            .expect("a sentence has a first word")
            .to_string();
        assert_eq!(
            sentence_word, resource_type,
            "case {case:?} ({owner:?}): the sentence's word and ResourceType must be the \
             same word, got {sentence_word:?} and {resource_type:?}"
        );
        assert!(
            VOCABULARY.contains(&resource_type.as_str()),
            "case {case:?}: ResourceType must be a resource type of this API ({VOCABULARY:?}), \
             got {resource_type:?}"
        );
        // A resource type, not a copy of the request's own bytes.
        assert!(
            !resource_type.contains("arn:"),
            "case {case:?}: ResourceType must not be built from the ARN, got {resource_type:?}"
        );
        // And never the name of the parameter the identifier arrived in: that is no resource
        // type, and the field is documented as one.
        assert!(
            !MEMBER_NAMES.contains(&resource_type.as_str()),
            "case {case:?}: ResourceType must name the missing resource's type, not the request \
             member it arrived in ({MEMBER_NAMES:?}), got {resource_type:?}"
        );

        // Which vocabulary the word comes from is what the OWNING service decides.
        let is_own_kind = resource_type == KIND_CONNECTOR || resource_type == KIND_CHALLENGE;
        match owner {
            Owner::ThisService => assert!(
                is_own_kind,
                "case {case:?}: a resource of this service is reported by one of its kinds, got \
                 {resource_type:?}"
            ),
            Owner::PrivateCa => assert_eq!(
                resource_type, TYPE_CERTIFICATE_AUTHORITY,
                "case {case:?}: a certificate authority is reported by Private CA's own resource \
                 type, got {resource_type:?}"
            ),
        }
    }
}

/// The resource TYPE an ARN names, read out of the ARN itself rather than out of a list: the
/// `<type>` half of the last `<type>/<id>` pair of its resource part (a challenge ARN being its
/// connector's ARN plus that pair), spelled as an API spells a resource type — so
/// `connector/<id>` is `Connector`, `connector/<id>/challenge/<id>` is `Challenge`, and
/// `certificate-authority/<id>` is `CertificateAuthority`.
fn resource_type_named_by(arn: &str) -> String {
    let resource = arn
        .splitn(6, ':')
        .nth(5)
        .unwrap_or_else(|| panic!("an ARN has a resource part, got {arn:?}"));
    let segments: Vec<&str> = resource.split('/').collect();
    let kind = segments[segments.len().saturating_sub(2)];
    kind.split('-')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// The word a 404 reports is the type of the resource its `ResourceId` NAMES, for every call
/// above: it matches the resource segment of the supplied ARN, never the parameter that ARN
/// arrived in and never the operation that was called.
///
/// Asserted against the ARN rather than against the row's own expectation, so a refusal reporting
/// the type of some OTHER resource — the connector a create would have made, say, over an ARN
/// naming a certificate authority — fails here even where both words are resource types.
#[tokio::test]
async fn the_word_is_the_type_of_the_resource_the_identifier_names() {
    for row in rows() {
        let case = row.case;
        let (router, _engine) = emulator_with_private_ca();
        let answer = row.call.send(&router, row.region, &row.arn).await;
        let expected = resource_type_named_by(&row.arn);

        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled 404 from {:?} for {:?}, got {} / {:?}",
            row.call,
            row.arn,
            answer.status,
            answer.body
        );
        assert_eq!(
            (answer.text("ResourceId"), answer.text("ResourceType")),
            (row.arn.clone(), expected.clone()),
            "case {case:?}: the refusal must identify the ARN it was handed and report the type \
             of the resource that ARN names ({expected:?}), got {:?}",
            answer.body
        );
    }
}

/// The words the service EXPORTS for those vocabularies are spelled as the owning API spells
/// them, so the builders and the responses cannot drift from it.
#[test]
fn the_service_speaks_the_words_the_model_spells() {
    for (what, exported, expected) in [
        ("the connector kind", scep::state::RESOURCE_TYPE_CONNECTOR, KIND_CONNECTOR),
        ("the challenge kind", scep::state::RESOURCE_TYPE_CHALLENGE, KIND_CHALLENGE),
        (
            "the referenced certificate authority's type",
            scep::state::RESOURCE_TYPE_CERTIFICATE_AUTHORITY,
            TYPE_CERTIFICATE_AUTHORITY,
        ),
    ] {
        assert_eq!(
            exported, expected,
            "case {what:?}: the service must spell this word as the owning API does, got \
             {exported:?}"
        );
        assert!(
            !MEMBER_NAMES.contains(&exported),
            "case {what:?}: a resource type must not be a request member's name, got {exported:?}"
        );
    }
}
