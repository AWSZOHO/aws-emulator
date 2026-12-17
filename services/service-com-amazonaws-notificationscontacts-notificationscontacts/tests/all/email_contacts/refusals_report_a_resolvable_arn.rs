// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY a refusal of this service reports, driven end to end over HTTP.
//!
//! RULE: a refusal this service words about one of its own resources reports the identity
//! the REQUEST carried — the ARN in the sentence, and the one in `resourceId`, is byte for
//! byte the ARN the call was addressed with — so what a client reads out of a refusal is an
//! identity this service's own API resolves, and never a path this service composed beneath
//! the ARN it was given. The rule holds whichever operation refused, whichever of this
//! service's resources could not be resolved, and whichever status the refusal carries: a
//! resource that owns no ARN of its own is still reported under the ARN it is addressed by.
//!
//! The ARN form it must stay inside is the modelled one:
//! `smithy_query(query="shape",shape="EmailContactArn")` gives
//! `^arn:aws:notifications-contacts::[0-9]{12}:emailcontact/[a-z0-9]{27}$` — one resource
//! word and one id, nothing deeper — and that is the only ARN member every ARN-addressed
//! operation of this service takes, so an identity outside it is one no later call of this
//! API can carry.
//!
//! The rows span what the rule generalises over: WHICH operation was refused (every
//! operation of this service's own plane that addresses a resource by ARN), WHICH resource
//! went missing (the contact, and the activation token addressed through the contact's
//! ARN), and WHICH status the refusal carries (the 404 for a resource that does not exist
//! and the 400 for a value compared against one that does).
//!
//! This suite is a child module of `tests/all/email_contacts.rs`, the suite that owns the
//! harness every case drives (the production `MultiServiceRouter`, restJson1 serialization
//! and the modelled-constraint walk), so the wire path and the engine are that one harness
//! rather than a second copy of it.

use serde_json::Value;

use super::{
    activate, create_ok, delete, emulator, error_code, get, issued_code, send_code, unknown_arn,
    Emulator,
};

/// The halves of the modelled `EmailContactArn` pattern
/// (`^arn:aws:notifications-contacts::[0-9]{12}:emailcontact/[a-z0-9]{27}$`), transcribed
/// from the model so the check below states the admitted form independently of the code
/// that produces one.
const ARN_SCHEME_AND_SERVICE: &str = "arn:aws:notifications-contacts::";
const ARN_RESOURCE_WORD: &str = "emailcontact";
const ARN_ACCOUNT_DIGITS: usize = 12;
const ARN_ID_LEN: usize = 27;

/// What an ARN of this service begins with, used to find one anywhere in a response body.
const ARN_SCHEME: &str = "arn:";

/// A well-formed activation code: seven lowercase alphanumerics, the modelled `Token`
/// (`len 7..7`, `^[a-z0-9]{7}$`), so the constraint walk admits every call below and only
/// stored state decides what it answers.
const WELL_FORMED_CODE: &str = "abc1234";

/// The extra path segment a refusal must not compose beneath the ARN it was given: the
/// resource word this service reports an activation token's TYPE under, which is a type
/// name and not part of any ARN the model publishes.
const TOKEN_RESOURCE_WORD: &str = "activation-token";

/// Whether `candidate` satisfies the modelled `EmailContactArn` — the one ARN form every
/// ARN-addressed operation of this service accepts, so the one form an identity a client
/// carries forward can take.
fn satisfies_the_modelled_arn(candidate: &str) -> bool {
    let Some(tail) = candidate.strip_prefix(ARN_SCHEME_AND_SERVICE) else {
        return false;
    };
    let Some((account, resource)) = tail.split_once(':') else {
        return false;
    };
    if account.len() != ARN_ACCOUNT_DIGITS || !account.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Some(id) = resource.strip_prefix(&format!("{ARN_RESOURCE_WORD}/")) else {
        return false;
    };
    id.len() == ARN_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
}

/// Every ARN-shaped run of text in `body`, whichever member it sits in: from an `arn:` up
/// to the first character an ARN cannot contain. A refusal that composed a deeper path
/// beneath the ARN it was given shows up here as a longer run than the one the request
/// carried.
fn arns_reported(body: &Value) -> Vec<String> {
    let text = body.to_string();
    let mut found = Vec::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find(ARN_SCHEME) {
        let tail = &rest[start..];
        let end = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '-' | '_' | '.')))
            .unwrap_or(tail.len());
        found.push(tail[..end].to_string());
        rest = &tail[end..];
    }
    found
}

/// The operations of this service's OWN plane that address a resource by ARN, and so word a
/// refusal that reports an identity.
///
/// `smithy_query(query="digest")` binds nine operations: `CreateEmailContact` and
/// `ListEmailContacts` address no resource, and the three tag operations belong to the
/// shared tagging frontend's plane, whose refusal carries no identity at all — leaving the
/// four below.
#[derive(Clone, Copy, Debug)]
enum AddressedByArn {
    GetEmailContact,
    DeleteEmailContact,
    SendActivationCode,
    ActivateEmailContact,
}

impl AddressedByArn {
    const ALL: [Self; 4] = [
        Self::GetEmailContact,
        Self::DeleteEmailContact,
        Self::SendActivationCode,
        Self::ActivateEmailContact,
    ];

    /// Make the call against `arn`, as a signed client would.
    async fn call(self, em: &Emulator, arn: &str) -> (u16, Value) {
        match self {
            Self::GetEmailContact => get(em, arn).await,
            Self::DeleteEmailContact => delete(em, arn).await,
            Self::SendActivationCode => send_code(em, arn).await,
            Self::ActivateEmailContact => activate(em, arn, WELL_FORMED_CODE).await,
        }
    }
}

/// Assert RULE: the refusal `body` reports the ARN `addressed` and nothing composed beneath
/// it, and the identity it reports is one this API still accepts.
async fn assert_reports_the_addressed_arn(
    em: &Emulator,
    case: &str,
    status: u16,
    body: &Value,
    addressed: &str,
) {
    assert!(
        status >= 400,
        "case {case:?}: the row must be a refusal, got {status} / {body:?}"
    );

    // Every ARN anywhere in the answer is the one the request carried, so no member of the
    // refusal can name a resource path the caller never addressed.
    let reported = arns_reported(body);
    assert!(
        !reported.is_empty(),
        "case {case:?}: the refusal must report the identity it is about, got {body:?}"
    );
    for arn in &reported {
        assert_eq!(
            arn, addressed,
            "case {case:?}: the refusal must report the arn the request carried and nothing \
             beneath it, got {arn:?} in {body:?}"
        );
        assert!(
            satisfies_the_modelled_arn(arn),
            "case {case:?}: the identity reported, {arn:?}, must satisfy the modelled \
             EmailContactArn, got {body:?}"
        );
    }

    // `resourceId`, where the shape carries one, is that same identity.
    if let Some(resource_id) = body.get("resourceId").and_then(Value::as_str) {
        assert_eq!(
            resource_id, addressed,
            "case {case:?}: resourceId must carry the arn the request addressed, got {body:?}"
        );
    }

    // And the identity is one a client can carry straight into a follow-up call: the
    // constraint walk admits it, so the answer turns on stored state (200 or the modelled
    // 404) rather than on the value's form.
    for arn in reported {
        let (status, read) = get(em, &arn).await;
        assert!(
            status == 200 || (status == 404 && error_code(&read) == "ResourceNotFoundException"),
            "case {case:?}: the reported identity {arn:?} must be an arn this API still \
             accepts, got {status} / {read:?}"
        );
    }
}

/// RULE: whichever operation refuses, whichever resource could not be resolved and
/// whatever status it carries, the refusal reports the ARN the request carried — never a
/// path composed beneath it.
#[tokio::test]
async fn every_refusal_reports_the_arn_the_request_carried() {
    let em = emulator();
    let mut rows: Vec<(String, String, u16, Value)> = Vec::new();

    // The contact itself cannot be resolved: one row per ARN-addressed operation, each on
    // its own well-formed ARN the store does not hold.
    for (seed, operation) in ['a', 'b', 'c', 'd'].into_iter().zip(AddressedByArn::ALL) {
        let arn = unknown_arn(seed);
        let (status, body) = operation.call(&em, &arn).await;
        rows.push((
            format!("{operation:?} on an arn the store does not hold"),
            arn,
            status,
            body,
        ));
    }

    // The contact resolves but the activation token addressed through its ARN does not:
    // the resource that went missing owns no ARN of its own, which is exactly the case a
    // composed path would be invented for.
    let tokenless = create_ok(&em, "tokenless", "tokenless@example.com").await;
    let (status, body) = activate(&em, &tokenless, WELL_FORMED_CODE).await;
    rows.push((
        "ActivateEmailContact on a contact holding no activation token".to_string(),
        tokenless,
        status,
        body,
    ));

    // The token resolves and the submitted code disagrees with it: the other status this
    // operation refuses with, whose sentence names the same identity.
    let awaiting = create_ok(&em, "awaiting", "awaiting@example.com").await;
    assert_eq!(
        send_code(&em, &awaiting).await.0,
        200,
        "setup: the send must mint the activation token"
    );
    let issued = issued_code(&em, &awaiting).expect("the send must persist a token");
    let disagreeing = if issued == WELL_FORMED_CODE {
        "zzzzzzz"
    } else {
        WELL_FORMED_CODE
    };
    let (status, body) = activate(&em, &awaiting, disagreeing).await;
    rows.push((
        "ActivateEmailContact with a code the outstanding token does not hold".to_string(),
        awaiting,
        status,
        body,
    ));

    for (case, addressed, status, body) in &rows {
        assert_reports_the_addressed_arn(&em, case, *status, body, addressed).await;
    }
}

/// RULE, from the other side: an identity composed beneath a contact's ARN is outside the
/// modelled `EmailContactArn`, so no operation of this service accepts one — which is why a
/// refusal may not report one. Every ARN-addressed operation refuses the composed value as
/// a malformed input instead of resolving anything.
#[tokio::test]
async fn a_path_composed_beneath_a_contact_arn_is_not_an_arn_this_api_accepts() {
    let em = emulator();
    let stored = create_ok(&em, "composed", "composed@example.com").await;

    // Rows differ along what the composed path hangs off — a contact this store holds and
    // one it does not — and along the segment composed onto it, which is a resource TYPE
    // word rather than anything the ARN pattern admits.
    for (case, contact_arn) in [
        ("a stored contact", stored.as_str()),
        ("an arn the store does not hold", &unknown_arn('e')),
    ] {
        for segment in [TOKEN_RESOURCE_WORD, "activation", ARN_RESOURCE_WORD] {
            let composed = format!("{contact_arn}/{segment}");
            assert!(
                !satisfies_the_modelled_arn(&composed),
                "case {case:?}: {composed:?} must fall outside the modelled EmailContactArn"
            );
            assert!(
                satisfies_the_modelled_arn(contact_arn),
                "case {case:?}: the contact's own arn {contact_arn:?} must satisfy the \
                 modelled EmailContactArn"
            );

            for operation in AddressedByArn::ALL {
                let (status, body) = operation.call(&em, &composed).await;
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: {operation:?} on {composed:?} must be refused as a \
                     malformed arn, got {status} / {body:?}"
                );
            }
        }
    }

    // Nothing the refused calls did touched the contact the composed paths hang off.
    assert_eq!(
        get(&em, &stored).await.0,
        200,
        "the contact the composed paths were built from must still read back"
    );
}
