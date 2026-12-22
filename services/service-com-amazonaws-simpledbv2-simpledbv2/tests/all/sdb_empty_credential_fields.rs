// SPDX-License-Identifier: CC0-1.0

//! A credential parameter of the Amazon SimpleDB 2009-04-15 wire that is PRESENT but
//! EMPTY.
//!
//! RULE: on that wire a credential parameter carrying no characters — empty, or nothing but
//! blanks — states nothing, so the request is judged as the request it is, one that did not
//! carry that parameter at all: an empty `SignatureVersion` states no version, an empty
//! `SignatureMethod` names no hash (so the request asks for the hash a request naming none
//! asks for), an empty `AWSAccessKeyId` names no key and an empty `Signature` carries none.
//! A parameter that DOES carry characters is still judged on them, trimmed.
//!
//! Why it matters: a request whose only credential parameter is empty presents no credential
//! at all, and what such a request is owed is this API's refusal of an unauthenticated call
//! (`MissingAuthenticationToken`, HTTP 403) — not an `InvalidParameterValue` faulting a value
//! it never stated. Reading one credential parameter as absent while faulting another for
//! being empty also makes the two readings of the same parameter disagree about what the
//! request presented.
//!
//! The rows span what the rule generalises over: each credential parameter this scheme
//! travels in, each way a parameter can carry no characters (empty, blanks only), the same
//! parameter carrying characters — right, wrong, and padded with blanks — and the parameter
//! left out altogether, which is the reading an empty one has to agree with.
//!
//! Every case drives the real wire path: the production `MultiServiceRouter` with request
//! authentication ON, so what is asserted is what a SimpleDB client observes.

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;

// The emulator that verifies every request, the key pair it publishes, the posting of a form
// with no `Authorization` header, the client-side signing of this scheme and the readings of
// this API's documents are the ones the suites beside this one already own: one copy of each,
// so no two suites can drift on what a client sends or on what an answer of this API says.
use crate::sdb_signature_version_2_reached_endpoint::{
    posted_form, signature_of, signed_fields, Answer,
};
use crate::simpledb_query_api::{authenticating_emulator, published_credentials, text_of, texts_of};

/// The address a client pointed at this emulator dials, and therefore signs for.
const CLIENT_HOST: &str = "127.0.0.1:9297";

/// The hashes this API's `SignatureMethod` publishes.
const HMAC_SHA1: &str = "HmacSHA1";
const HMAC_SHA256: &str = "HmacSHA256";

/// The sentences this API states for the refusals this table expects, as its own error
/// envelope words them.
const MISSING_AUTHENTICATION_SENTENCE: &str =
    "The request must contain either a valid (registered) AWS access key ID or X.509 \
     certificate.";
const INCOMPLETE_SIGNATURE_SENTENCE: &str = "The request signature does not conform to AWS \
                                             standards.";

/// What a row expects of the answer.
enum Expected {
    /// The request is authenticated and the action it names is served.
    Served,
    /// The request is refused with this status, code and sentence.
    Refused {
        status: u16,
        code: &'static str,
        message: String,
    },
}

/// One row: the credential parameters the request carries as written, whether the client
/// then names the published key and signs the fields, and what the surface must answer.
struct Row {
    case: &'static str,
    /// The credential parameters the request carries verbatim, empty values included.
    credential: Vec<(&'static str, &'static str)>,
    /// `Some(hash)`: the client adds the access key this emulator published and the
    /// signature of the fields as they stand, hashed that way — a conforming client, whose
    /// credential verifies. `None`: the fields are posted exactly as written.
    signed_with: Option<&'static str>,
    expected: Expected,
}

/// The refusal a request stating a signature version this API does not publish is owed, as
/// this API words it for the value it actually stated.
fn invalid_version(stated: &str) -> Expected {
    Expected::Refused {
        status: 400,
        code: "InvalidParameterValue",
        message: format!(
            "Value (\"{stated}\") for parameter SignatureVersion is invalid. SignatureVersion \
             must be 2."
        ),
    }
}

/// The refusal a request naming a hash this API does not publish is owed, worded for the
/// value it stated and the hashes the parameter admits.
fn invalid_method(stated: &str) -> Expected {
    Expected::Refused {
        status: 400,
        code: "InvalidParameterValue",
        message: format!(
            "Value (\"{stated}\") for parameter SignatureMethod is invalid. SignatureMethod \
             must be one of [{HMAC_SHA1}, {HMAC_SHA256}]."
        ),
    }
}

/// This API's refusal of a request presenting no credential at all.
fn missing_authentication() -> Expected {
    Expected::Refused {
        status: 403,
        code: "MissingAuthenticationToken",
        message: MISSING_AUTHENTICATION_SENTENCE.to_string(),
    }
}

/// The rows: every credential parameter of this scheme, carrying no characters and carrying
/// some.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the version parameter present and empty, with no other credential — a \
                   request presenting none",
            credential: vec![("SignatureVersion", "")],
            signed_with: None,
            expected: missing_authentication(),
        },
        Row {
            case: "the version parameter carrying nothing but blanks, with no other \
                   credential",
            credential: vec![("SignatureVersion", "   ")],
            signed_with: None,
            expected: missing_authentication(),
        },
        Row {
            case: "the version parameter present and empty beside a credential that verifies",
            credential: vec![("SignatureVersion", "")],
            signed_with: Some(HMAC_SHA256),
            expected: Expected::Served,
        },
        Row {
            case: "the hash parameter present and empty beside a credential that verifies, \
                   signed with the hash a request naming none asks for",
            credential: vec![("SignatureVersion", "2"), ("SignatureMethod", "")],
            signed_with: Some(HMAC_SHA256),
            expected: Expected::Served,
        },
        Row {
            case: "the hash parameter carrying nothing but blanks beside a credential that \
                   verifies",
            credential: vec![("SignatureVersion", "2"), ("SignatureMethod", " ")],
            signed_with: Some(HMAC_SHA256),
            expected: Expected::Served,
        },
        Row {
            case: "the version and the hash parameters both present and empty beside a \
                   credential that verifies",
            credential: vec![("SignatureVersion", ""), ("SignatureMethod", "")],
            signed_with: Some(HMAC_SHA256),
            expected: Expected::Served,
        },
        Row {
            case: "no hash parameter at all, which is the reading an empty one has to agree \
                   with",
            credential: vec![("SignatureVersion", "2")],
            signed_with: Some(HMAC_SHA256),
            expected: Expected::Served,
        },
        Row {
            case: "the access key parameter present and empty, which names no key",
            credential: vec![
                ("SignatureVersion", "2"),
                ("AWSAccessKeyId", ""),
                ("Signature", "YmFzZTY0c2lnbmF0dXJl"),
            ],
            signed_with: None,
            expected: missing_authentication(),
        },
        Row {
            case: "the access key parameter carrying nothing but blanks",
            credential: vec![
                ("SignatureVersion", "2"),
                ("AWSAccessKeyId", "  "),
                ("Signature", "YmFzZTY0c2lnbmF0dXJl"),
            ],
            signed_with: None,
            expected: missing_authentication(),
        },
        Row {
            case: "the signature parameter present and empty, which carries no signature",
            credential: vec![
                ("SignatureVersion", "2"),
                ("AWSAccessKeyId", "AKIDEXAMPLE"),
                ("Signature", ""),
            ],
            signed_with: None,
            expected: Expected::Refused {
                status: 403,
                code: "IncompleteSignature",
                message: INCOMPLETE_SIGNATURE_SENTENCE.to_string(),
            },
        },
        Row {
            case: "the version parameter stating the version this API publishes, padded with \
                   blanks",
            credential: vec![("SignatureVersion", " 2 ")],
            signed_with: Some(HMAC_SHA256),
            expected: Expected::Served,
        },
        Row {
            case: "the version parameter stating a version this API does not publish",
            credential: vec![
                ("SignatureVersion", "1"),
                ("AWSAccessKeyId", "AKIDEXAMPLE"),
                ("Signature", "YmFzZTY0c2lnbmF0dXJl"),
            ],
            signed_with: None,
            expected: invalid_version("1"),
        },
        Row {
            case: "the version parameter stating a version this API does not publish, padded \
                   with blanks",
            credential: vec![
                ("SignatureVersion", " 1 "),
                ("AWSAccessKeyId", "AKIDEXAMPLE"),
                ("Signature", "YmFzZTY0c2lnbmF0dXJl"),
            ],
            signed_with: None,
            expected: invalid_version("1"),
        },
        Row {
            case: "the hash parameter naming a hash this API does not publish",
            credential: vec![
                ("SignatureVersion", "2"),
                ("SignatureMethod", "HmacMD5"),
                ("AWSAccessKeyId", "AKIDEXAMPLE"),
                ("Signature", "YmFzZTY0c2lnbmF0dXJl"),
            ],
            signed_with: None,
            expected: invalid_method("HmacMD5"),
        },
        Row {
            case: "the hash parameter naming the other hash this API publishes, signed with it",
            credential: vec![("SignatureVersion", "2"), ("SignatureMethod", HMAC_SHA1)],
            signed_with: Some(HMAC_SHA1),
            expected: Expected::Served,
        },
        Row {
            case: "the hash parameter naming the hash every current client signs with",
            credential: vec![("SignatureVersion", "2"), ("SignatureMethod", HMAC_SHA256)],
            signed_with: Some(HMAC_SHA256),
            expected: Expected::Served,
        },
    ]
}

/// Post `row` as a `CreateDomain` for `domain`: its credential parameters as written, and —
/// when the row signs — the published access key and the signature of those very fields.
async fn answer_for(
    router: &smithy_server_runtime::MultiServiceRouter,
    domain: &str,
    row: &Row,
) -> Answer {
    let mut fields: Vec<(String, String)> = vec![
        ("Action".to_string(), "CreateDomain".to_string()),
        ("Version".to_string(), API_VERSION.to_string()),
        ("DomainName".to_string(), domain.to_string()),
    ];
    for (name, value) in &row.credential {
        fields.push(((*name).to_string(), (*value).to_string()));
    }
    if let Some(hash) = row.signed_with {
        let (key_id, secret) = published_credentials();
        fields.push(("AWSAccessKeyId".to_string(), key_id));
        let signature = signature_of(CLIENT_HOST, hash, &secret, &fields);
        fields.push(("Signature".to_string(), signature));
    }
    posted_form(router, CLIENT_HOST, &fields).await
}

/// The domain names a signed `ListDomains` reports, sorted — the read-back every row's claim
/// about what it created is judged by.
async fn listed_domains(router: &smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    let (key_id, secret) = published_credentials();
    let fields = signed_fields(
        CLIENT_HOST,
        HMAC_SHA256,
        &key_id,
        &secret,
        &[("Action", "ListDomains"), ("Version", API_VERSION)],
    );
    let answer = posted_form(router, CLIENT_HOST, &fields).await;
    assert_eq!(
        answer.status, 200,
        "reading the account's domains back must be served, got {} with {}",
        answer.status, answer.body
    );
    let mut names = texts_of(&answer.body, "DomainName");
    names.sort();
    names
}

/// The domain a row names, so the read-back below says exactly which rows were served.
fn domain_of(index: usize) -> String {
    format!("empty-credential-row-{index}")
}

#[tokio::test]
async fn a_credential_parameter_carrying_no_characters_states_nothing() {
    let router = authenticating_emulator();
    let mut served: Vec<String> = Vec::new();

    for (index, row) in rows().iter().enumerate() {
        let domain = domain_of(index);
        let answer = answer_for(&router, &domain, row).await;
        let Answer {
            status,
            content_type,
            body,
        } = &answer;
        assert!(
            content_type.starts_with("text/xml") && !body.contains("__type"),
            "case {:?}: every answer of this wire is this API's own XML document, got \
             {content_type:?} with {body}",
            row.case
        );
        match &row.expected {
            Expected::Served => {
                assert_eq!(
                    *status, 200,
                    "case {:?}: expected the action to be served, got {status} with {body}",
                    row.case
                );
                assert!(
                    body.contains("<CreateDomainResponse"),
                    "case {:?}: expected that action's own response envelope, got {body}",
                    row.case
                );
                served.push(domain);
            }
            Expected::Refused {
                status: expected_status,
                code,
                message,
            } => {
                assert_eq!(
                    status, expected_status,
                    "case {:?}: expected HTTP {expected_status}, got {status} with {body}",
                    row.case
                );
                assert_eq!(
                    text_of(body, "Code").unwrap_or_default(),
                    *code,
                    "case {:?}: expected the code {code} this API publishes for it, got {body}",
                    row.case
                );
                assert_eq!(
                    text_of(body, "Message").unwrap_or_default(),
                    *message,
                    "case {:?}: expected the sentence {message:?}, got {body}",
                    row.case
                );
            }
        }
    }

    // What each row actually did: only the rows whose credential verified created the domain
    // they named, so a refusal wrote nothing and a served request wrote its domain.
    served.sort();
    assert_eq!(
        listed_domains(&router).await,
        served,
        "case after every row: exactly the rows served above may have created their domain"
    );
}
