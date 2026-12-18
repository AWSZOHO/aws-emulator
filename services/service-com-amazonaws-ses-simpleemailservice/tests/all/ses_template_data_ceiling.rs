// SPDX-License-Identifier: CC0-1.0

//! The ceiling the model states for a templated send's replacement values, end to
//! end over the wire.
//!
//! Every call here goes through `MultiServiceRouter::dispatch`, so each one is a
//! real awsQuery request: form-urlencoded body in, XML out, one shared engine
//! behind all of them. What is asserted is the RULE every member of this service
//! that carries template data follows, over a SET of sizes rather than one recorded
//! payload: a `@length` maximum is INCLUSIVE, so a value of exactly the modelled
//! maximum is accepted and the send is answered with the message the service logged,
//! while one byte past it is refused by the boundary walk.
//!
//! The rows differ along what the rule generalises over: the size of the value
//! (empty, small, one byte under the maximum, exactly the maximum, one byte past
//! it) and which member carries it — the single send's `TemplateData`, the bulk
//! send's per-call `DefaultTemplateData`, and one destination's own
//! `ReplacementTemplateData`, which are the three members of this service's send
//! paths targeting that shape.

use crate::harness::{
    call, element, elements, emulator_and_engine, error_envelope, field, settle_verifications,
    Field,
};
use smithy_server_runtime::MultiServiceRouter;

/// The characters `TemplateData` admits: the shape carries `@length {min: 0, max:
/// 262144}` (`smithy_query(query="shape",shape="TemplateData")`), and a `@length`
/// maximum is inclusive, so this size is the largest value every member targeting
/// the shape takes.
const MAX_TEMPLATE_DATA: usize = 262_144;

/// The identity every send below is sent from, verified through
/// `VerifyEmailIdentity`.
const SENDER: &str = "ceiling-sender@example.com";

/// The domain the recipient is in, verified so a SANDBOX account's recipient check
/// is never the reason a send is refused.
const RECIPIENT_DOMAIN: &str = "example.net";

/// The one recipient every send below addresses.
fn recipient() -> String {
    format!("ceiling-recipient@{RECIPIENT_DOMAIN}")
}

/// The template every send below composes from.
const TEMPLATE: &str = "ceiling-template";

/// The error code this query API answers every structural refusal with.
const VALIDATION_ERROR: &str = "ValidationError";

/// A JSON object of exactly `size` bytes — the replacement values a send carries,
/// grown by padding one value rather than by adding members, so every row is the
/// same document at a different size.
///
/// A size too small for an object is filled with the padding alone: what is under
/// test is the member's LENGTH, which the boundary walk reads before anything parses
/// the value.
fn template_data(size: usize) -> String {
    const ENVELOPE: usize = r#"{"pad":""}"#.len();
    if size < ENVELOPE {
        return "p".repeat(size);
    }
    format!(r#"{{"pad":"{}"}}"#, "p".repeat(size - ENVELOPE))
}

/// An emulator holding the identities and the template every send below needs, with
/// the sending identity's verification carried through.
async fn emulator_ready() -> MultiServiceRouter {
    let (router, engine) = emulator_and_engine();
    let setup: Vec<(&str, Vec<Field>)> = vec![
        ("VerifyEmailIdentity", vec![field("EmailAddress", SENDER)]),
        (
            "VerifyDomainIdentity",
            vec![field("Domain", RECIPIENT_DOMAIN)],
        ),
        (
            "CreateTemplate",
            vec![
                field("Template.TemplateName", TEMPLATE),
                field("Template.SubjectPart", "Hello {{pad}}"),
                field("Template.TextPart", "Hello {{pad}}"),
            ],
        ),
    ];
    for (action, params) in setup {
        let (status, body) = call(&router, action, &params).await;
        assert_eq!(
            status, 200,
            "case setup {action}: expected 200, got {status} with {body}"
        );
    }
    // Asking for a verification only STARTS it, so the store is settled past the
    // span the clock owes those records before any send goes out.
    settle_verifications(&engine);
    router
}

/// Which member of which operation a row sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    /// `SendTemplatedEmail$TemplateData`.
    Single,
    /// `SendBulkTemplatedEmail$DefaultTemplateData`.
    BulkDefault,
    /// `BulkEmailDestination$ReplacementTemplateData`.
    BulkReplacement,
}

impl Member {
    /// The operation this member belongs to.
    fn action(self) -> &'static str {
        match self {
            Self::Single => "SendTemplatedEmail",
            Self::BulkDefault | Self::BulkReplacement => "SendBulkTemplatedEmail",
        }
    }

    /// The member's own name on the wire, which is what a case is reported as.
    fn name(self) -> &'static str {
        match self {
            Self::Single => "TemplateData",
            Self::BulkDefault => "DefaultTemplateData",
            Self::BulkReplacement => "ReplacementTemplateData",
        }
    }

    /// The form fields of a send carrying `data` in this member, with every other
    /// member of the request held fixed.
    fn fields(self, data: String) -> Vec<Field> {
        let mut params = vec![field("Source", SENDER), field("Template", TEMPLATE)];
        match self {
            Self::Single => {
                params.push(field("Destination.ToAddresses.member.1", recipient()));
                params.push(field("TemplateData", data));
            }
            Self::BulkDefault => {
                params.push(field(
                    "Destinations.member.1.Destination.ToAddresses.member.1",
                    recipient(),
                ));
                params.push(field("DefaultTemplateData", data));
            }
            Self::BulkReplacement => {
                params.push(field(
                    "Destinations.member.1.Destination.ToAddresses.member.1",
                    recipient(),
                ));
                params.push(field("DefaultTemplateData", "{}"));
                params.push(field("Destinations.member.1.ReplacementTemplateData", data));
            }
        }
        params
    }

    /// The id the accepted send was logged under, read out of the answer the way a
    /// client reads it: the single send reports one `MessageId`, the bulk send one
    /// status entry per destination.
    fn accepted_message_id(self, body: &str) -> Option<String> {
        match self {
            Self::Single => element(body, "MessageId"),
            Self::BulkDefault | Self::BulkReplacement => {
                let entry = elements(body, "member").into_iter().next()?;
                if element(&entry, "Status").as_deref() != Some("Success") {
                    return None;
                }
                element(&entry, "MessageId")
            }
        }
    }
}

#[tokio::test]
async fn template_data_at_the_modelled_ceiling_is_accepted_and_one_byte_past_it_is_refused() {
    let router = emulator_ready().await;
    // The sizes the rule generalises over: the shape's own minimum, a small value,
    // the character under the maximum, the maximum itself, and one past it.
    let sizes: [(usize, bool); 5] = [
        (0, true),
        (16, true),
        (MAX_TEMPLATE_DATA - 1, true),
        (MAX_TEMPLATE_DATA, true),
        (MAX_TEMPLATE_DATA + 1, false),
    ];
    let mut accepted_ids: Vec<String> = Vec::new();
    for member in [Member::Single, Member::BulkDefault, Member::BulkReplacement] {
        for (size, accepted) in sizes {
            // `DefaultTemplateData` is `@required`, so the empty value is not a row
            // for it: a member the request leaves off the wire is a different
            // refusal class from one carrying a value of the smallest admitted size.
            if size == 0 && member == Member::BulkDefault {
                continue;
            }
            let case = format!("{} of {size} bytes", member.name());
            let (status, body) = call(
                &router,
                member.action(),
                &member.fields(template_data(size)),
            )
            .await;
            if accepted {
                assert_eq!(
                    status,
                    200,
                    "case {case}: expected 200, got {status} with {}",
                    body.chars().take(400).collect::<String>()
                );
                let message_id = member.accepted_message_id(&body).unwrap_or_else(|| {
                    panic!(
                        "case {case}: expected an accepted send to report the id it was logged \
                         under, got {}",
                        body.chars().take(400).collect::<String>()
                    )
                });
                assert!(
                    !message_id.is_empty() && !accepted_ids.contains(&message_id),
                    "case {case}: expected a fresh message id, got {message_id:?} among \
                     {accepted_ids:?}"
                );
                accepted_ids.push(message_id);
                continue;
            }
            assert_eq!(
                status,
                400,
                "case {case}: expected 400, got {status} with {}",
                body.chars().take(400).collect::<String>()
            );
            let (code, message) = error_envelope(&body);
            assert_eq!(
                code.as_deref(),
                Some(VALIDATION_ERROR),
                "case {case}: expected {VALIDATION_ERROR}, got {code:?}"
            );
            assert!(
                message.as_deref().is_some_and(|stated| stated
                    .contains(&format!("length less than or equal to {MAX_TEMPLATE_DATA}"))),
                "case {case}: expected the refusal to state the modelled maximum, got {}",
                message
                    .unwrap_or_default()
                    .chars()
                    .take(200)
                    .collect::<String>()
            );
        }
    }

    // Every accepted send above is counted against the account's 24-hour quota,
    // which is what reads them back out of the send log.
    let (status, body) = call(&router, "GetSendQuota", &[]).await;
    assert_eq!(
        status, 200,
        "case GetSendQuota: expected 200, got {status} with {body}"
    );
    let sent = element(&body, "SentLast24Hours")
        .and_then(|text| text.parse::<f64>().ok())
        .unwrap_or_default();
    assert_eq!(
        sent,
        accepted_ids.len() as f64,
        "case the send log: expected the {} accepted sends to be counted, got {sent}",
        accepted_ids.len()
    );
}
