// SPDX-License-Identifier: CC0-1.0

//! `PutEmailIdentityDkimSigningAttributes`, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, label decoding, the handler and serialization are all
//! exercised, and what the write persisted is read back through `GetEmailIdentity`.
//!
//! The rules these cases pin:
//!
//! * The call CONFIGURES DKIM for the domain identity the path names, by the method
//!   `SigningAttributesOrigin` states — `AWS_SES`, where SES owns the key pair and
//!   publishes the records, or `EXTERNAL`, where the caller's own key signs — and the
//!   configuration it writes is the one every later read of that identity reports: the
//!   token set and the publishing zone the response states are the ones the identity's read
//!   states, and they are the ones a create states for an identity configured that way. The
//!   Easy DKIM token set belongs to the DOMAIN, so reconfiguring an Easy DKIM setup keeps
//!   the records its owner was told to publish, while a caller-owned setup's token set is
//!   the selector that names the caller's public key — and only a setup whose keys SES
//!   publishes reports a publishing zone at all.
//! * The setup the call configures is a key pair SES has not looked for the records of yet,
//!   so the DKIM verification it reports is `NOT_STARTED` ("the DKIM verification process
//!   hasn't been initiated for the domain") and becomes `PENDING` ("the verification process
//!   was initiated, but Amazon SES hasn't yet detected the DKIM records") once SES's search
//!   for those records has run — which is what a client driving the documented progression
//!   publishes the new records on.
//! * A key length the call names is the FUTURE pair's: `NextSigningKeyLength` is "the key
//!   length of the future DKIM key pair to be generated" and `CurrentSigningKeyLength` "the
//!   key length of the DKIM key pair in use", so a change writes the next length and leaves
//!   the pair in use — and the length it was generated at — alone, while configuring Easy
//!   DKIM for an identity SES holds no pair for generates one at the length the call names.
//! * A private key a caller supplies has to be one SES can sign with: "the private key must
//!   use 1024 or 2048-bit RSA encryption, and must be encoded using base64 encoding", so a
//!   key of another algorithm, a key of another length and bytes that are no key at all are
//!   each refused with `BadRequestException` and the one sentence SES states for signing
//!   attributes it cannot configure a setup from — the same sentence a pair missing one of
//!   its two halves earns, whichever operation takes those attributes — and a refused call
//!   configures nothing.
//!
//! The rows span what those rules generalise over: the method the request names and the
//! method the identity already used (each of the four transitions between them), the key
//! length an Easy DKIM request asks for (each length the model publishes, and none at all),
//! the kind of private key a caller supplies (RSA at a published length, RSA at a length
//! past it, two other signature algorithms, and base64 carrying no key), the halves of a
//! caller-owned setup a request leaves out, the identity's spelling and kind, and each way
//! the identity lookup can miss.

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::ops::types::DKIM_SIGNING_KEY_LENGTH_VALUES;
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    easy_dkim_tokens, email_identity_not_found, identity_key, SesStatus,
    BYO_DKIM_SIGNING_ATTRIBUTES_INVALID, ComAmazonawsSesv2SimpleemailserviceV2State,
    DKIM_BASE_SIGNING_KEY_LENGTH, DKIM_PUBLICATION_HOST,
};

use crate::json_wire::{Reply, Ses};

/// `POST /v2/email/identities`, which starts verifying an identity.
async fn create(ses: &Ses, body: Value) -> Reply {
    ses.call("POST", "/v2/email/identities", Some(body)).await
}

/// `PUT /v2/email/identities/{EmailIdentity}/dkim/signing`, the operation under test.
async fn configure(ses: &Ses, identity: &str, body: Value) -> Reply {
    ses.call(
        "PUT",
        &format!("/v2/email/identities/{identity}/dkim/signing"),
        Some(body),
    )
    .await
}

/// `GET /v2/email/identities/{EmailIdentity}`, which reports the configuration back.
async fn read(ses: &Ses, identity: &str) -> Reply {
    ses.call("GET", &format!("/v2/email/identities/{identity}"), None)
        .await
}

/// `PUT /v2/email/identities/{EmailIdentity}/dkim`, which switches DKIM signing on or off.
async fn set_signing(ses: &Ses, identity: &str, enabled: bool) -> Reply {
    ses.call(
        "PUT",
        &format!("/v2/email/identities/{identity}/dkim"),
        Some(json!({ "SigningEnabled": enabled })),
    )
    .await
}

/// The `DkimAttributes` object a read reported, or `Value::Null` when it reported none.
fn dkim(reply: &Reply) -> Value {
    reply
        .body
        .get("DkimAttributes")
        .cloned()
        .unwrap_or(Value::Null)
}

/// A string member of `value`, or `None` where it carries none.
fn member(value: &Value, member: &str) -> Option<String> {
    value
        .get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// A list-of-strings member of `value`, which is the empty list where it carries none.
fn list(value: &Value, member: &str) -> Vec<String> {
    value
        .get(member)
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// A real RSA private key of the modulus length `size`, base64-encoded as
/// `DomainSigningPrivateKey` carries one: the key's PKCS#8 document, which is what a caller
/// strips the PEM armour off.
fn rsa_private_key(size: ::aws_lc_rs::rsa::KeySize) -> String {
    use ::aws_lc_rs::encoding::AsDer as _;

    let key = ::aws_lc_rs::rsa::PrivateDecryptingKey::generate(size).expect("an RSA key pair");
    let document = key.as_der().expect("the key's PKCS#8 document");
    ::aws_smithy_types::base64::encode(document.as_ref())
}

/// A real private key of a signature algorithm that is NOT RSA, encoded the same way.
fn other_algorithm_private_key(algorithm: &'static ::rcgen::SignatureAlgorithm) -> String {
    let key = ::rcgen::KeyPair::generate_for(algorithm).expect("a key pair");
    ::aws_smithy_types::base64::encode(key.serialize_der())
}

/// Base64 that decodes to bytes which are no private key of any algorithm.
fn not_a_private_key() -> String {
    ::aws_smithy_types::base64::encode(b"these bytes are not a key")
}

/// The token set SES tells the owner of `identity` to publish for an Easy DKIM setup — the
/// DOMAIN's set, which is what makes it the same set before and after a reconfiguration.
fn easy_dkim_token_set(identity: &str) -> Vec<String> {
    easy_dkim_tokens(&identity_key(identity))
}

/// What the identity's token set is once the write has been applied.
enum Tokens {
    /// The Easy DKIM records SES publishes the keys for.
    EasyDkimOfTheDomain,
    /// The selector naming the caller's own public key.
    TheSelector(&'static str),
}

/// One accepted reconfiguration: the setup the identity starts with, the write, and the
/// configuration both the write and every later read then report.
struct Accepted {
    case: &'static str,
    /// The identity the case creates, writes and reads.
    identity: &'static str,
    /// The `CreateEmailIdentity` body that fixes the setup the write starts from.
    create: fn(&'static str) -> Value,
    /// The write's body, built when the case runs so it can carry real key material.
    configure: fn() -> Value,
    /// Whether SES owns the key pair afterwards, which is the one condition under which it
    /// publishes the keys itself and so reports a publishing zone.
    ses_owns_the_key: bool,
    /// `DkimAttributes$SigningAttributesOrigin` afterwards.
    origin: &'static str,
    /// `DkimAttributes$NextSigningKeyLength` afterwards.
    next_key_length: &'static str,
    /// `DkimAttributes$CurrentSigningKeyLength` afterwards, and `None` where SES holds no
    /// generated key pair for the identity and so reports no length in use.
    current_key_length: Option<&'static str>,
    /// `DkimAttributes$Tokens` afterwards.
    tokens: Tokens,
}

/// The selector the caller-owned cases name their own public key with.
const SELECTOR: &str = "selector9";

fn accepted() -> Vec<Accepted> {
    vec![
        Accepted {
            case: "Easy DKIM asked for again, with no attributes at all",
            identity: "again.example.com",
            create: |identity| json!({ "EmailIdentity": identity }),
            configure: || json!({ "SigningAttributesOrigin": "AWS_SES" }),
            ses_owns_the_key: true,
            origin: "AWS_SES",
            // The create generated the pair at the Easy DKIM default, and a request that
            // names no key length changes none.
            next_key_length: "RSA_2048_BIT",
            current_key_length: Some("RSA_2048_BIT"),
            tokens: Tokens::EasyDkimOfTheDomain,
        },
        Accepted {
            case: "the Easy DKIM key length changed to the shorter published length",
            identity: "shorter.example.com",
            create: |identity| json!({ "EmailIdentity": identity }),
            configure: || {
                json!({
                    "SigningAttributesOrigin": "AWS_SES",
                    "SigningAttributes": { "NextSigningKeyLength": "RSA_1024_BIT" },
                })
            },
            ses_owns_the_key: true,
            origin: "AWS_SES",
            next_key_length: "RSA_1024_BIT",
            // The pair SES generated at the create is still the pair in use: the shorter
            // length is the one the NEXT pair is generated at.
            current_key_length: Some("RSA_2048_BIT"),
            tokens: Tokens::EasyDkimOfTheDomain,
        },
        Accepted {
            case: "the Easy DKIM key length changed to the longer published length",
            identity: "longer.example.org",
            create: |identity| {
                json!({
                    "EmailIdentity": identity,
                    "DkimSigningAttributes": { "NextSigningKeyLength": "RSA_1024_BIT" },
                })
            },
            configure: || {
                json!({
                    "SigningAttributesOrigin": "AWS_SES",
                    "SigningAttributes": { "NextSigningKeyLength": "RSA_2048_BIT" },
                })
            },
            ses_owns_the_key: true,
            origin: "AWS_SES",
            next_key_length: "RSA_2048_BIT",
            // The create generated this identity's pair at the shorter length, so that is
            // the pair still in use after the change.
            current_key_length: Some("RSA_1024_BIT"),
            tokens: Tokens::EasyDkimOfTheDomain,
        },
        Accepted {
            case: "Easy DKIM configured for a domain whose key pair the caller owned",
            identity: "was.byo.example.net",
            create: |identity| {
                json!({
                    "EmailIdentity": identity,
                    "DkimSigningAttributes": {
                        "DomainSigningSelector": "selector1",
                        "DomainSigningPrivateKey": rsa_private_key(
                            ::aws_lc_rs::rsa::KeySize::Rsa2048,
                        ),
                    },
                })
            },
            configure: || json!({ "SigningAttributesOrigin": "AWS_SES" }),
            ses_owns_the_key: true,
            origin: "AWS_SES",
            // SES held no Easy DKIM key for this identity, so the pair it now generates is
            // generated at the Easy DKIM default length.
            next_key_length: "RSA_2048_BIT",
            current_key_length: Some("RSA_2048_BIT"),
            tokens: Tokens::EasyDkimOfTheDomain,
        },
        Accepted {
            case: "Bring Your Own DKIM configured for a domain SES held the keys for",
            identity: "byo.example.com",
            create: |identity| json!({ "EmailIdentity": identity }),
            configure: || {
                json!({
                    "SigningAttributesOrigin": "EXTERNAL",
                    "SigningAttributes": {
                        "DomainSigningSelector": SELECTOR,
                        "DomainSigningPrivateKey": rsa_private_key(
                            ::aws_lc_rs::rsa::KeySize::Rsa2048,
                        ),
                    },
                })
            },
            ses_owns_the_key: false,
            origin: "EXTERNAL",
            // SES generated no key pair for a caller-owned setup, so it reports no key
            // length in use and the service's base length as the next one.
            next_key_length: DKIM_BASE_SIGNING_KEY_LENGTH,
            current_key_length: None,
            tokens: Tokens::TheSelector(SELECTOR),
        },
        Accepted {
            case: "Bring Your Own DKIM configured on a domain spelled in mixed case",
            identity: "Mixed.Case.Example.NET",
            create: |identity| json!({ "EmailIdentity": identity }),
            configure: || {
                json!({
                    "SigningAttributesOrigin": "EXTERNAL",
                    "SigningAttributes": {
                        "DomainSigningSelector": SELECTOR,
                        "DomainSigningPrivateKey": rsa_private_key(
                            ::aws_lc_rs::rsa::KeySize::Rsa2048,
                        ),
                    },
                })
            },
            ses_owns_the_key: false,
            origin: "EXTERNAL",
            next_key_length: DKIM_BASE_SIGNING_KEY_LENGTH,
            current_key_length: None,
            tokens: Tokens::TheSelector(SELECTOR),
        },
        Accepted {
            case: "Bring Your Own DKIM replaced on a subdomain whose keys the caller owned",
            identity: "mail.sub.example.org",
            create: |identity| {
                json!({
                    "EmailIdentity": identity,
                    "DkimSigningAttributes": {
                        "DomainSigningSelector": "selector1",
                        "DomainSigningPrivateKey": rsa_private_key(
                            ::aws_lc_rs::rsa::KeySize::Rsa2048,
                        ),
                    },
                })
            },
            configure: || {
                json!({
                    "SigningAttributesOrigin": "EXTERNAL",
                    "SigningAttributes": {
                        "DomainSigningSelector": SELECTOR,
                        "DomainSigningPrivateKey": rsa_private_key(
                            ::aws_lc_rs::rsa::KeySize::Rsa2048,
                        ),
                    },
                })
            },
            ses_owns_the_key: false,
            origin: "EXTERNAL",
            next_key_length: DKIM_BASE_SIGNING_KEY_LENGTH,
            current_key_length: None,
            tokens: Tokens::TheSelector(SELECTOR),
        },
    ]
}

#[tokio::test]
async fn the_write_and_every_later_read_report_the_configuration_it_wrote() {
    for case in accepted() {
        let label = case.case;
        let ses = Ses::new();
        let created = create(&ses, (case.create)(case.identity)).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected the identity to be created, got {} with {}",
            created.status, created.body
        );

        let written = configure(&ses, case.identity, (case.configure)()).await;
        assert_eq!(
            written.status, 200,
            "case {label:?}: expected the configuration to be accepted, got {} with {}",
            written.status, written.body
        );

        // SES has a key pair it has not looked for the records of yet, so the DKIM
        // verification of the setup this call configured has not been initiated.
        assert_eq!(
            member(&written.body, "DkimStatus").as_deref(),
            Some("NOT_STARTED"),
            "case {label:?}: expected the configured setup's detection not to have started, got {}",
            written.body
        );

        // The publishing zone is reported for exactly the setups whose keys SES publishes.
        let expected_zone = case
            .ses_owns_the_key
            .then(|| DKIM_PUBLICATION_HOST.to_string());
        assert_eq!(
            member(&written.body, "SigningHostedZone"),
            expected_zone,
            "case {label:?}: expected {expected_zone:?} as the publishing zone, got {}",
            written.body
        );

        let expected_tokens = match case.tokens {
            Tokens::EasyDkimOfTheDomain => easy_dkim_token_set(case.identity),
            Tokens::TheSelector(selector) => vec![selector.to_string()],
        };
        assert_eq!(
            list(&written.body, "DkimTokens"),
            expected_tokens,
            "case {label:?}: expected {expected_tokens:?} as the token set, got {}",
            written.body
        );

        // ...and the read reports the same facts, beside the method and the key lengths the
        // write configured: one configuration, however it is asked for. Its status has moved
        // on, because SES has since looked for the records of the setup the write
        // configured and has not found them.
        let read_back = read(&ses, case.identity).await;
        assert_eq!(
            read_back.status, 200,
            "case {label:?}: expected the identity to be readable, got {} with {}",
            read_back.status, read_back.body
        );
        let attributes = dkim(&read_back);
        assert_eq!(
            (
                member(&attributes, "Status"),
                member(&attributes, "SigningHostedZone"),
                list(&attributes, "Tokens"),
                member(&attributes, "SigningAttributesOrigin"),
                member(&attributes, "NextSigningKeyLength"),
                member(&attributes, "CurrentSigningKeyLength"),
            ),
            (
                Some("PENDING".to_string()),
                expected_zone.clone(),
                expected_tokens.clone(),
                Some(case.origin.to_string()),
                Some(case.next_key_length.to_string()),
                case.current_key_length.map(str::to_string),
            ),
            "case {label:?}: expected the read to report the configuration the write made, \
             got {attributes}"
        );

        // A second read reports it unchanged, so a client that published what one read told
        // it keeps reading the same records back.
        let again = dkim(&read(&ses, case.identity).await);
        assert_eq!(
            (
                member(&again, "SigningHostedZone"),
                list(&again, "Tokens"),
                member(&again, "SigningAttributesOrigin"),
                member(&again, "NextSigningKeyLength"),
                member(&again, "CurrentSigningKeyLength"),
            ),
            (
                expected_zone,
                expected_tokens,
                Some(case.origin.to_string()),
                Some(case.next_key_length.to_string()),
                case.current_key_length.map(str::to_string),
            ),
            "case {label:?}: expected the same configuration on a second read, got {again}"
        );
    }
}

/// One request that configures nothing: what it carries, and the refusal it earns.
struct Refused {
    case: &'static str,
    /// The write's body, built when the case runs so it can carry real key material.
    configure: fn() -> Value,
    /// Whether the request states Bring Your Own DKIM signing attributes SES cannot
    /// configure a setup from, which is the class whose sentence this surface is recorded
    /// answering ([`BYO_DKIM_SIGNING_ATTRIBUTES_INVALID`]).
    byo_dkim_attributes: bool,
}

fn refused() -> Vec<Refused> {
    vec![
        Refused {
            // The documented requirement on the member: RSA, and nothing else.
            case: "a private key on an elliptic curve rather than RSA",
            configure: || {
                byo_dkim(other_algorithm_private_key(
                    &::rcgen::PKCS_ECDSA_P256_SHA256,
                ))
            },
            byo_dkim_attributes: true,
        },
        Refused {
            case: "a private key of another signature algorithm again",
            configure: || byo_dkim(other_algorithm_private_key(&::rcgen::PKCS_ED25519)),
            byo_dkim_attributes: true,
        },
        Refused {
            case: "base64 that carries no private key at all",
            configure: || byo_dkim(not_a_private_key()),
            byo_dkim_attributes: true,
        },
        Refused {
            // An RSA key one step past the longer of the two lengths SES signs with.
            case: "an RSA private key of a length SES does not sign with",
            configure: || byo_dkim(rsa_private_key(::aws_lc_rs::rsa::KeySize::Rsa4096)),
            byo_dkim_attributes: true,
        },
        Refused {
            case: "a caller-owned setup with no private key",
            configure: || {
                json!({
                    "SigningAttributesOrigin": "EXTERNAL",
                    "SigningAttributes": { "DomainSigningSelector": SELECTOR },
                })
            },
            byo_dkim_attributes: true,
        },
        Refused {
            case: "a caller-owned setup with no selector",
            configure: || {
                json!({
                    "SigningAttributesOrigin": "EXTERNAL",
                    "SigningAttributes": {
                        "DomainSigningPrivateKey": rsa_private_key(
                            ::aws_lc_rs::rsa::KeySize::Rsa2048,
                        ),
                    },
                })
            },
            byo_dkim_attributes: true,
        },
        Refused {
            case: "a caller-owned setup with neither half of the key pair",
            configure: || json!({ "SigningAttributesOrigin": "EXTERNAL" }),
            byo_dkim_attributes: true,
        },
        Refused {
            case: "Easy DKIM asked for with the caller's own key pair",
            configure: || {
                json!({
                    "SigningAttributesOrigin": "AWS_SES",
                    "SigningAttributes": {
                        "DomainSigningSelector": SELECTOR,
                        "DomainSigningPrivateKey": rsa_private_key(
                            ::aws_lc_rs::rsa::KeySize::Rsa2048,
                        ),
                    },
                })
            },
            byo_dkim_attributes: false,
        },
        Refused {
            // "None of the values are allowed - use the SigningAttributesOrigin parameter
            // instead."
            case: "the method stated a second time inside the attributes",
            configure: || {
                json!({
                    "SigningAttributesOrigin": "AWS_SES",
                    "SigningAttributes": { "DomainSigningAttributesOrigin": "AWS_SES" },
                })
            },
            byo_dkim_attributes: false,
        },
        Refused {
            // The operation documents two methods; a Region names a replication this
            // operation does not configure.
            case: "a Region named as the method",
            configure: || json!({ "SigningAttributesOrigin": "AWS_SES_US_EAST_1" }),
            byo_dkim_attributes: false,
        },
    ]
}

/// A caller-owned setup carrying `private_key`.
fn byo_dkim(private_key: String) -> Value {
    json!({
        "SigningAttributesOrigin": "EXTERNAL",
        "SigningAttributes": {
            "DomainSigningSelector": SELECTOR,
            "DomainSigningPrivateKey": private_key,
        },
    })
}

#[tokio::test]
async fn a_request_that_configures_nothing_is_refused_and_leaves_the_setup_as_it_was() {
    const IDENTITY: &str = "refusals.example.com";

    for case in refused() {
        let label = case.case;
        let ses = Ses::new();
        let created = create(&ses, json!({ "EmailIdentity": IDENTITY })).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: expected the identity to be created, got {} with {}",
            created.status, created.body
        );
        let before = dkim(&read(&ses, IDENTITY).await);

        let refused = configure(&ses, IDENTITY, (case.configure)()).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "BadRequestException"),
            "case {label:?}: expected the request to be refused as invalid input, got {} \
             {:?} with {}",
            refused.status,
            refused.error_code(),
            refused.body
        );
        // Every refusal states why, and one of signing attributes SES cannot configure a
        // setup from states the sentence SES states for that class: the pair the caller has
        // to supply, naming neither which half was wrong nor anything of the key.
        if case.byo_dkim_attributes {
            assert_eq!(
                refused.message(),
                BYO_DKIM_SIGNING_ATTRIBUTES_INVALID,
                "case {label:?}: expected the sentence SES states for signing attributes it \
                 cannot configure a setup from, got {:?}",
                refused.message()
            );
        } else {
            assert!(
                !refused.message().is_empty(),
                "case {label:?}: expected the refusal to state why, got {}",
                refused.body
            );
        }

        let after = dkim(&read(&ses, IDENTITY).await);
        assert_eq!(
            after, before,
            "case {label:?}: expected the refused request to configure nothing, got {after} \
             where {before} stood"
        );
    }
}

#[tokio::test]
async fn a_create_that_states_half_a_caller_owned_setup_earns_the_same_sentence() {
    // `DkimSigningAttributes` is the same shape on the create, which states the same
    // sentence for a pair it cannot configure a setup from, so a client reading it is
    // answered the same way whichever call it configured DKIM through.
    for (case, attributes) in [
        (
            "a create with no private key",
            json!({ "DomainSigningSelector": SELECTOR }),
        ),
        (
            "a create with no selector",
            json!({
                "DomainSigningPrivateKey": rsa_private_key(::aws_lc_rs::rsa::KeySize::Rsa2048),
            }),
        ),
    ] {
        let ses = Ses::new();
        let refused = create(
            &ses,
            json!({
                "EmailIdentity": "half.example.com",
                "DkimSigningAttributes": attributes,
            }),
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code().as_str(),
                refused.message().as_str()
            ),
            (
                400,
                "BadRequestException",
                BYO_DKIM_SIGNING_ATTRIBUTES_INVALID
            ),
            "case {case:?}: expected the sentence SES states for signing attributes it cannot \
             configure a setup from, got {} {:?} with {}",
            refused.status,
            refused.error_code(),
            refused.body
        );
    }
}

#[tokio::test]
async fn an_identity_the_account_does_not_hold_has_no_dkim_configuration_to_write() {
    const MISSING: &str = "never-created.example.com";
    const ADDRESS: &str = "someone@address.example.com";

    let ses = Ses::new();
    let created = create(&ses, json!({ "EmailIdentity": ADDRESS })).await;
    assert_eq!(
        created.status, 200,
        "case {ADDRESS:?}: expected the identity to be created, got {} with {}",
        created.status, created.body
    );

    // A name the account holds no identity under names no configuration to write.
    let answer = configure(
        &ses,
        MISSING,
        json!({ "SigningAttributesOrigin": "AWS_SES" }),
    )
    .await;
    assert_eq!(
        (
            answer.status,
            answer.error_code().as_str(),
            answer.message().as_str()
        ),
        (
            404,
            "NotFoundException",
            email_identity_not_found(MISSING).as_str()
        ),
        "case \"an identity the account does not hold\": expected the modelled 404, got {} \
         {:?} with {}",
        answer.status,
        answer.error_code(),
        answer.body
    );

    // DKIM signs a DOMAIN's mail, so an email-address identity has no DKIM configuration
    // of its own to write.
    let answer = configure(
        &ses,
        ADDRESS,
        json!({ "SigningAttributesOrigin": "AWS_SES" }),
    )
    .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "BadRequestException"),
        "case \"an email address identity\": expected the request to be refused as invalid \
         input, got {} {:?} with {}",
        answer.status,
        answer.error_code(),
        answer.body
    );
}

#[tokio::test]
async fn a_key_length_change_schedules_the_next_pair_and_leaves_the_one_in_use() {
    // Every pairing of the length an identity's Easy-DKIM pair was GENERATED at with the
    // length a later change asks for, over the catalog of lengths the model publishes
    // (`DkimSigningKeyLength`, which this crate states once as
    // `DKIM_SIGNING_KEY_LENGTH_VALUES`), plus the change that names no length at all. The
    // pair in use is the one SES generated, so it is the same through every change; the
    // length the NEXT pair is generated at is whatever the last change named.
    let requested_lengths: Vec<Option<&str>> = DKIM_SIGNING_KEY_LENGTH_VALUES
        .iter()
        .copied()
        .map(Some)
        .chain([None])
        .collect();
    for generated_at in DKIM_SIGNING_KEY_LENGTH_VALUES {
        for requested in &requested_lengths {
            let label = format!("generated at {generated_at}, changed to {requested:?}");
            let identity = format!(
                "{}-to-{}.example.com",
                generated_at.to_lowercase().replace('_', "-"),
                requested.unwrap_or("nothing").to_lowercase().replace('_', "-")
            );
            let ses = Ses::new();
            let created = create(
                &ses,
                json!({
                    "EmailIdentity": identity,
                    "DkimSigningAttributes": { "NextSigningKeyLength": generated_at },
                }),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "case {label:?}: expected the identity to be created, got {} with {}",
                created.status, created.body
            );
            // The create is where SES generated the pair, so both lengths are the one it
            // was generated at.
            let at_create = dkim(&created);
            assert_eq!(
                (
                    member(&at_create, "CurrentSigningKeyLength"),
                    member(&at_create, "NextSigningKeyLength"),
                ),
                (
                    Some(generated_at.to_string()),
                    Some(generated_at.to_string())
                ),
                "case {label:?}: expected the generated pair's length as both the one in use \
                 and the next one, got {at_create}"
            );

            let attributes = match requested {
                Some(length) => json!({ "NextSigningKeyLength": length }),
                None => json!({}),
            };
            let written = configure(
                &ses,
                &identity,
                json!({
                    "SigningAttributesOrigin": "AWS_SES",
                    "SigningAttributes": attributes,
                }),
            )
            .await;
            assert_eq!(
                written.status, 200,
                "case {label:?}: expected the change to be accepted, got {} with {}",
                written.status, written.body
            );
            // The change configured a pair SES has not looked for the records of yet.
            assert_eq!(
                member(&written.body, "DkimStatus").as_deref(),
                Some("NOT_STARTED"),
                "case {label:?}: expected the configured setup's detection not to have \
                 started, got {}",
                written.body
            );

            // A change that names no length changes none, so the next pair is still the
            // one the identity was already scheduled for.
            let expected_next = requested.unwrap_or(generated_at);
            let after = dkim(&read(&ses, &identity).await);
            assert_eq!(
                (
                    member(&after, "CurrentSigningKeyLength"),
                    member(&after, "NextSigningKeyLength"),
                    member(&after, "Status"),
                ),
                (
                    Some(generated_at.to_string()),
                    Some(expected_next.to_string()),
                    Some("PENDING".to_string()),
                ),
                "case {label:?}: expected the pair in use to be unchanged at {generated_at} \
                 with {expected_next} scheduled next, got {after}"
            );

            // And a second change moves the next length again while the pair in use stays
            // exactly where it was: nothing has generated another one.
            let again = configure(
                &ses,
                &identity,
                json!({
                    "SigningAttributesOrigin": "AWS_SES",
                    "SigningAttributes": { "NextSigningKeyLength": generated_at },
                }),
            )
            .await;
            assert_eq!(
                again.status, 200,
                "case {label:?}: expected the second change to be accepted, got {} with {}",
                again.status, again.body
            );
            let settled = dkim(&read(&ses, &identity).await);
            assert_eq!(
                (
                    member(&settled, "CurrentSigningKeyLength"),
                    member(&settled, "NextSigningKeyLength"),
                ),
                (
                    Some(generated_at.to_string()),
                    Some(generated_at.to_string())
                ),
                "case {label:?}: expected the pair in use to be unchanged after a second \
                 change, got {settled}"
            );
        }
    }
}

/// Record that the search of the account's DNS has FOUND the Easy-DKIM records of
/// `identity` and that the identity they prove is verified — the state the publication pass
/// and the clock leave an identity in once its owner has published what SES told it to
/// publish. The records themselves live in the DNS service's store, which the cross-service
/// suite drives (`core/router/tests/all/sesv2_domain_identity_dkim_publication.rs`); here the
/// outcome of that search is written directly, so a single-service case can ask what a
/// reconfiguration does to a setup whose records ARE there.
fn record_the_records_as_found(ses: &Ses, identity: &str) {
    let state = ses
        .engine
        .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
    let mut store = state.lock();
    let record = store
        .identities
        .get_mut(&identity_key(identity))
        .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
    record.dkim_records_found_at = Some(::std::time::SystemTime::now());
    record.verification_status = SesStatus::Success;
    record.verified_for_sending = true;
    record.dkim.status = SesStatus::Success;
}

#[tokio::test]
async fn a_change_is_detected_again_only_where_the_configured_records_are_published() {
    // The other side of the NOT_STARTED rule, for a domain whose records the search has
    // already FOUND: the status the next search reports is what that search sees. An Easy
    // DKIM key-length change leaves the token set alone, so the records SES looks for are
    // the ones it has found and the setup reads `SUCCESS` again; a change of METHOD gives
    // SES a different record set, which nothing has found yet, so the setup is back to
    // `PENDING` whatever the identity's own verification says.
    const ROTATED: &str = "found.rotated.example.com";
    const REPLACED: &str = "found.replaced.example.com";

    for (identity, attributes, expected) in [
        (
            ROTATED,
            json!({
                "SigningAttributesOrigin": "AWS_SES",
                "SigningAttributes": { "NextSigningKeyLength": "RSA_1024_BIT" },
            }),
            "SUCCESS",
        ),
        (
            REPLACED,
            json!({
                "SigningAttributesOrigin": "EXTERNAL",
                "SigningAttributes": {
                    "DomainSigningSelector": SELECTOR,
                    "DomainSigningPrivateKey": rsa_private_key(
                        ::aws_lc_rs::rsa::KeySize::Rsa2048,
                    ),
                },
            }),
            "PENDING",
        ),
    ] {
        let ses = Ses::new();
        let created = create(&ses, json!({ "EmailIdentity": identity })).await;
        assert_eq!(
            created.status, 200,
            "case {identity:?}: expected the identity to be created, got {} with {}",
            created.status, created.body
        );
        record_the_records_as_found(&ses, identity);

        let written = configure(&ses, identity, attributes).await;
        assert_eq!(
            written.status, 200,
            "case {identity:?}: expected the configuration to be accepted, got {} with {}",
            written.status, written.body
        );
        // Whatever the records show, the call itself has initiated nothing yet.
        assert_eq!(
            member(&written.body, "DkimStatus").as_deref(),
            Some("NOT_STARTED"),
            "case {identity:?}: expected the configured setup's detection not to have \
             started, got {}",
            written.body
        );

        let after = dkim(&read(&ses, identity).await);
        assert_eq!(
            member(&after, "Status").as_deref(),
            Some(expected),
            "case {identity:?}: expected the search that has now run to report {expected}, \
             got {after}"
        );
    }
}

#[tokio::test]
async fn configuring_the_key_leaves_signing_switched_where_the_account_switched_it() {
    const IDENTITY: &str = "signing.example.com";

    for enabled in [false, true] {
        let ses = Ses::new();
        let created = create(&ses, json!({ "EmailIdentity": IDENTITY })).await;
        assert_eq!(
            created.status, 200,
            "case {enabled:?}: expected the identity to be created, got {} with {}",
            created.status, created.body
        );
        let switched = set_signing(&ses, IDENTITY, enabled).await;
        assert_eq!(
            switched.status, 200,
            "case {enabled:?}: expected the signing setting to be written, got {} with {}",
            switched.status, switched.body
        );

        // Each configuration this operation can write, one after the other: which key
        // signs is this call's to change, whether the identity signs at all is not.
        for body in [
            byo_dkim(rsa_private_key(::aws_lc_rs::rsa::KeySize::Rsa2048)),
            json!({ "SigningAttributesOrigin": "AWS_SES" }),
        ] {
            let written = configure(&ses, IDENTITY, body).await;
            assert_eq!(
                written.status, 200,
                "case {enabled:?}: expected the configuration to be accepted, got {} with {}",
                written.status, written.body
            );
            let attributes = dkim(&read(&ses, IDENTITY).await);
            assert_eq!(
                attributes.get("SigningEnabled").and_then(Value::as_bool),
                Some(enabled),
                "case {enabled:?}: expected the signing setting the account wrote to stand, \
                 got {attributes}"
            );
        }
    }
}
