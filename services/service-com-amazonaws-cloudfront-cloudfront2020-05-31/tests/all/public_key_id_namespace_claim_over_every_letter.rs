// SPDX-License-Identifier: CC0-1.0

//! WHICH sentence the one public key not-found code carries, read over the CROSS PRODUCT of the
//! namespace letter a submitted `Id` opens with and the WIDTH its body is written at, end to end
//! over HTTP.
//!
//! RULE under test: `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey`
//! address their key by an `Id` that is a plain `string` `@httpLabel` with no `@pattern` and no
//! `@length`, and model `AccessDenied` (403) and `NoSuchPublicKey` (404) and no argument error at
//! all (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,\
//! UpdatePublicKey,DeletePublicKey",model_path="services/\
//! service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/\
//! com-amazonaws-cloudfront-cloudfront2020-05-31.json")`), so ONE code and ONE status carry two
//! sentences and the MESSAGE is the whole of what tells them apart. CloudFront issues an
//! identifier for a kind of its LETTER mint as that kind's own namespace letter over a body of the
//! issued width in the identifier alphabet, so a value that CLAIMS a namespace of that mint which
//! a public key does not own — ANOTHER kind's namespace letter, at any width, or the public key's
//! OWN letter over a body of any other width or outside the alphabet — was written as an
//! identifier that was issued for something else, and the route reports the identifier it cannot
//! READ. A value that claims NO namespace of that mint — one opening under a letter no kind of
//! this service issues an identifier under, at any width — says nothing about which kind could
//! have answered to it, so it is resolved against the STORE, and so is this kind's own letter over
//! a body of the issued width: WHICH identifier of a form a public key IS issued in was ever
//! issued is a property of the store, and the key it holds none under is the key reported ABSENT.
//!
//! The rows are the cross product of what the rule generalises over:
//!
//! * the LEADING CHARACTER: every namespace letter this service issues an identifier under, taken
//!   from the crate's own catalog ([`ID_NAMESPACE_LETTERS`] — the public key's own, the
//!   shared-form family's, and both field-level encryption records') rather than written out here,
//!   beside a letter that catalog does not hold;
//! * the WIDTH of the body: the issued width ([`ISSUED_ENTITY_ID_LEN`]) and each bound either side
//!   of it — one character short, one past, none at all — and far wider;
//! * for the public key's own letter at the issued width, the ALPHABET the body is written in: the
//!   issued form, the same body in lower case, and the same body broken by a separator.
//!
//! Every row is driven through all four operations addressed by a public key `Id`, and the key
//! this account really holds is read back afterwards under the version its create handed out:
//! these are reporting calls and refused mutations, so none of them may change what a later caller
//! sees. Both sentences are fixed text, so no row may see its value echoed back.
//!
//! What the STORE adds to this reading — a value this account really holds another kind's record
//! under, whatever form it is written in — is
//! [`crate::public_key_identifier_branch_boundary`]'s, and the forms of this service's OTHER mint
//! are [`crate::public_key_id_keyed_outside_the_entity_mint`]'s; this suite reads the VALUE alone.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ID_NAMESPACE_LETTERS, ISSUED_ENTITY_ID_LEN, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};

/// The sentence `NoSuchPublicKey` carries for an `Id` the account holds no key under, written out
/// here rather than read off the crate under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out for the same
/// reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// A letter the catalog of namespace letters does not hold, so a value opening with it claims no
/// namespace of this service's letter mint. Asserted against that catalog below rather than
/// assumed.
const LETTER_OF_NO_NAMESPACE: char = 'W';

/// The caller reference and name the one key this suite stands up is created under.
const REFERENCE: &str = "public-key-namespace-claim";

/// The one key this account holds, and the document a refused update submits for it.
struct Held {
    id: String,
    etag: String,
    document: String,
}

/// `GET /2020-05-31/public-key/{Id}/config` — the second reader of the one stored record.
async fn get_key_config(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        None,
        None,
    )
    .await
}

/// `PUT /2020-05-31/public-key/{Id}/config` with the `PublicKeyConfig` document `body`, under the
/// version token `if_match`.
async fn update_key(router: &MultiServiceRouter, id: &str, body: &str, if_match: &str) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        Some(body),
        Some(if_match),
    )
    .await
}

/// Upload the one key this account holds.
async fn hold(router: &MultiServiceRouter) -> Held {
    let key = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(2, 'N'),
        comment: Some("the key every refusal below must leave alone".to_string()),
    };
    let created = create_key(router, &key.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    Held {
        id: created.root().text_at("Id").unwrap_or_default().to_string(),
        etag: created.header("etag").to_string(),
        document: Key {
            comment: Some("never stored".to_string()),
            ..key
        }
        .xml(),
    }
}

/// A body of `width` characters of the identifier alphabet, cycling its digits and uppercase
/// letters so no row is a value this emulator ever minted.
fn body(width: usize) -> String {
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"
        .chars()
        .cycle()
        .take(width)
        .collect()
}

/// The sentence the one code owes `id`, stated from the RULE rather than taken from the producer
/// under test: a value opening under a namespace letter of this service's letter mint earns the
/// identifier the route cannot read unless it is written exactly as a public key's identifier is
/// issued — [`PUBLIC_KEY_ID_PREFIX`] over a body of the issued width in the identifier alphabet —
/// and every value claiming no namespace of that mint is the store's to answer for.
fn sentence(id: &str) -> &'static str {
    let issued_form = id
        .strip_prefix(PUBLIC_KEY_ID_PREFIX)
        .is_some_and(|rest| {
            rest.chars().count() == ISSUED_ENTITY_ID_LEN - 1
                && rest.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        });
    let claims_a_namespace = id
        .chars()
        .next()
        .is_some_and(|letter| ID_NAMESPACE_LETTERS.contains(&letter));
    if claims_a_namespace && !issued_form {
        UNREADABLE_IDENTIFIER
    } else {
        NO_SUCH_PUBLIC_KEY
    }
}

/// Assert one refusal: HTTP 404, the one modelled not-found code, the sentence `expected`, and
/// that nothing of the submitted value is echoed back.
fn assert_refusal(answer: &Answer, case: &str, expected: &str, id: &str) {
    assert_eq!(
        answer.status, 404,
        "case {case}: expected HTTP 404, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "NoSuchPublicKey",
        "case {case}: expected NoSuchPublicKey, got {}",
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case}: expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains(id),
        "case {case}: both sentences are fixed text, so the refusal must not echo {id:?}, got \
         {message:?}"
    );
}

/// RULE: the sentence the one not-found code carries follows the NAMESPACE the submitted value
/// claims and the WIDTH it is written at — the issued form under this kind's own letter is the
/// store's to answer for, every other claim on this mint's namespaces could never have been issued
/// as a public key's identifier, and a value claiming no namespace of it reaches the store at every
/// width.
#[tokio::test]
async fn the_namespace_a_value_claims_decides_which_sentence_the_one_code_carries() {
    let router = emulator();
    let held = hold(&router).await;
    let issued_body = ISSUED_ENTITY_ID_LEN - 1;
    assert_eq!(
        held.id.chars().count(),
        ISSUED_ENTITY_ID_LEN,
        "expected CreatePublicKey to mint an id of the issued width, got {:?}",
        held.id
    );
    assert!(
        !ID_NAMESPACE_LETTERS.contains(&LETTER_OF_NO_NAMESPACE),
        "expected {LETTER_OF_NO_NAMESPACE:?} to be a letter no kind of this service issues an \
         identifier under, but the catalog {ID_NAMESPACE_LETTERS:?} holds it"
    );

    // Every namespace letter this service issues an identifier under, beside one it does not, at
    // the issued width and at each bound either side of it.
    let mut rows: Vec<(String, String)> = Vec::new();
    for letter in ID_NAMESPACE_LETTERS
        .iter()
        .copied()
        .chain([LETTER_OF_NO_NAMESPACE])
    {
        let named = if letter == PUBLIC_KEY_ID_PREFIX {
            "the public key's own letter".to_string()
        } else if letter == LETTER_OF_NO_NAMESPACE {
            "a letter no kind of this service issues an identifier under".to_string()
        } else {
            format!("the namespace letter {letter:?} of another kind of this mint")
        };
        for (width_case, width) in [
            ("the issued width", issued_body),
            ("one character short of the issued width", issued_body - 1),
            ("one character past the issued width", issued_body + 1),
            ("no body at all", 0),
            ("a body far wider than the issued width", issued_body * 3),
        ] {
            rows.push((
                format!("{named} over {width_case}"),
                format!("{letter}{}", body(width)),
            ));
        }
    }
    // The ALPHABET, read at the one width this kind's identifiers are issued at: the issued form,
    // the same body recased, and the same body broken by a separator.
    rows.push((
        "the public key's own letter over a body of the issued width in lower case".to_string(),
        format!("{PUBLIC_KEY_ID_PREFIX}{}", body(issued_body).to_lowercase()),
    ));
    rows.push((
        "the public key's own letter over a body of the issued width broken by a separator"
            .to_string(),
        format!(
            "{PUBLIC_KEY_ID_PREFIX}{}-{}",
            body(issued_body - 2),
            body(1)
        ),
    ));

    for (case, id) in &rows {
        assert_ne!(
            *id, held.id,
            "case {case:?}: the value submitted must not be the id the account holds"
        );
        let expected = sentence(id);
        for (operation, answer) in [
            ("GetPublicKey", get_key(&router, id).await),
            ("GetPublicKeyConfig", get_key_config(&router, id).await),
            (
                "UpdatePublicKey",
                update_key(&router, id, &held.document, &held.etag).await,
            ),
            (
                "DeletePublicKey",
                delete_key(&router, id, Some(&held.etag)).await,
            ),
        ] {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?})"),
                expected,
                id,
            );
        }
    }

    // The control: the key the account really holds still answers at its own id, under the version
    // its create handed out, so not one row above touched the record.
    let still = get_key(&router, &held.id).await;
    assert_eq!(
        still.status, 200,
        "case the held key after every refusal: expected HTTP 200, got {} with {}",
        still.status, still.raw
    );
    assert_eq!(
        still.header("etag"),
        held.etag,
        "case the held key after every refusal: expected the version its create handed out \
         ({:?}), got {:?}",
        held.etag,
        still.header("etag")
    );
}
