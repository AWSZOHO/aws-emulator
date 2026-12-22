// SPDX-License-Identifier: CC0-1.0

//! What a template's CONTENT has to be for this account to record it, and what a rendering of a
//! recorded one reports about the content it reads, end to end over the wire.
//!
//! Every call here goes through `MultiServiceRouter::dispatch`, so each one is a real awsQuery
//! request: form-urlencoded body in, XML out, one shared engine behind all of them. What is
//! asserted is the RULE each operation follows over a SET of inputs rather than one recorded
//! request:
//!
//! * a template is "the content of the email, composed of a subject line and either an HTML
//!   part or a text-only part" (`Template`), so a request carrying NEITHER body part is refused
//!   and records nothing, while the identical request carrying either one is recorded;
//! * every part a request carries is COMPILED in the template language a template is written
//!   in, so a part the renderer cannot parse is refused as the modelled `InvalidTemplate` and
//!   records nothing — and a refused update leaves the stored template exactly as it was —
//!   while the same construct written closed is recorded and renders; a part past the counts a
//!   parse is made within is one no parse was made of rather than one a parse rejected, so it
//!   is recorded;
//! * a recorded template naming a PARTIAL is accepted, and the rendering that cannot resolve
//!   the partial reports it as the modelled `InvalidTemplate` NAMING the partial, rather than
//!   as a fault of the caller's replacement values.

use crate::harness::{call, element, emulator, error_envelope, field, xml_text, Field};
use smithy_server_runtime::MultiServiceRouter;

/// Which member of `Template` a case writes its part into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Subject,
    Text,
    Html,
}

impl Part {
    /// Every member a part can be written into, so each rule is asserted over all three.
    fn every() -> [Self; 3] {
        [Self::Subject, Self::Text, Self::Html]
    }

    /// The form field this member arrives in.
    fn member(self) -> &'static str {
        match self {
            Self::Subject => "Template.SubjectPart",
            Self::Text => "Template.TextPart",
            Self::Html => "Template.HtmlPart",
        }
    }
}

/// One `Template` as a request carries it: a member a case leaves out is a member the request
/// does not send at all.
#[derive(Debug, Clone, Default)]
struct Content {
    subject: Option<String>,
    text: Option<String>,
    html: Option<String>,
}

impl Content {
    /// A whole template: a subject line and both bodies, all of them renderable.
    fn whole() -> Self {
        Self {
            subject: Some("Your receipt".to_string()),
            text: Some("Thanks for your order.".to_string()),
            html: Some("<p>Thanks for your order.</p>".to_string()),
        }
    }

    /// The same content with `part` replaced by `value`.
    fn with(mut self, part: Part, value: &str) -> Self {
        let value = Some(value.to_string());
        match part {
            Part::Subject => self.subject = value,
            Part::Text => self.text = value,
            Part::Html => self.html = value,
        }
        self
    }

    /// The form fields this content contributes, under `name`.
    fn fields(&self, name: &str) -> Vec<Field> {
        let mut fields: Vec<Field> = vec![field("Template.TemplateName", name)];
        for (member, value) in [
            (Part::Subject.member(), &self.subject),
            (Part::Text.member(), &self.text),
            (Part::Html.member(), &self.html),
        ] {
            if let Some(value) = value {
                fields.push(field(member, value.clone()));
            }
        }
        fields
    }
}

/// What `GetTemplate` reports for one template: its name and each part it carries, `None` for a
/// member the response leaves out.
type Reported = (Option<String>, Option<String>, Option<String>, Option<String>);

/// One `CreateTemplate` or `UpdateTemplate` call: `(status, body)`.
async fn write_template(
    router: &MultiServiceRouter,
    action: &str,
    name: &str,
    content: &Content,
) -> (u16, String) {
    call(router, action, &content.fields(name)).await
}

/// `CreateTemplate`, asserting it was accepted.
async fn create_template(router: &MultiServiceRouter, case: &str, name: &str, content: &Content) {
    let (status, body) = write_template(router, "CreateTemplate", name, content).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CreateTemplate({name:?}), got {status} with {body}"
    );
}

/// One `GetTemplate` call: `(status, body)`.
async fn get_template_raw(router: &MultiServiceRouter, name: &str) -> (u16, String) {
    call(router, "GetTemplate", &[field("TemplateName", name)]).await
}

/// What `GetTemplate` reports for `name`, asserting it answered.
async fn reported_template(router: &MultiServiceRouter, case: &str, name: &str) -> Reported {
    let (status, body) = get_template_raw(router, name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetTemplate({name:?}), got {status} with {body}"
    );
    let template = element(&body, "Template").unwrap_or_else(|| {
        panic!("case {case:?}: GetTemplate({name:?}) must report a Template, got {body}")
    });
    let read = |tag: &str| element(&template, tag).map(|text| xml_text(&text));
    (
        read("TemplateName"),
        read("SubjectPart"),
        read("TextPart"),
        read("HtmlPart"),
    )
}

/// Assert that the account holds no template under `name`, which is what a refused write must
/// leave behind.
async fn holds_no_template(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, body) = get_template_raw(router, name).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a refused write must record nothing under {name:?}, got {status} \
         with {body}"
    );
    assert_eq!(
        element(&body, "Code").as_deref(),
        Some("TemplateDoesNotExist"),
        "case {case:?}: expected TemplateDoesNotExist for {name:?}, got {body}"
    );
}

/// The sentence this service states a part its renderer could not compile with, which carries
/// no variable part at all.
const COMPILATION_FAILED: &str = "Handlebars compilation failed for input Template Content";

/// Parts the renderer cannot parse, each written in the language a template is written in but
/// left in a state no parse accepts: a block left open (each block helper the language
/// defines), a close that closes nothing, a close the engine cannot reach, a mismatched close,
/// a comment left open and a tag left open.
fn uncompilable_parts() -> Vec<(&'static str, String)> {
    vec![
        ("a conditional block left open", "{{#if vip}}gold member".to_string()),
        ("a repetition left open", "{{#each items}}one".to_string()),
        ("a negated block left open", "{{#unless vip}}standard".to_string()),
        ("a context block left open", "{{#with order}}{{id}}".to_string()),
        ("a close that closes nothing", "{{/if}}".to_string()),
        (
            "a close the engine reads inside a comment",
            "{{#if vip}}{{!-- {{/if}} --}}".to_string(),
        ),
        (
            "a close naming another block",
            "{{#if vip}}gold{{/each}}".to_string(),
        ),
        ("a comment left open", "{{!-- never closed".to_string()),
        ("a tag left open", "Hello {{name".to_string()),
        (
            "a block left open inside one that is closed",
            "{{#if vip}}{{#each items}}one{{/if}}".to_string(),
        ),
    ]
}

/// Parts the renderer parses, including the closed spelling of each construct refused above.
fn compilable_parts() -> Vec<(&'static str, String)> {
    vec![
        ("the conditional closed", "{{#if vip}}gold member{{/if}}".to_string()),
        (
            "the repetition closed",
            "{{#each items}}one{{/each}}".to_string(),
        ),
        (
            "the negated block closed",
            "{{#unless vip}}standard{{/unless}}".to_string(),
        ),
        (
            "the context block closed",
            "{{#with order}}{{id}}{{/with}}".to_string(),
        ),
        ("the comment closed", "{{!-- a note --}}body".to_string()),
        ("the tag closed", "Hello {{name}}".to_string()),
        ("plain text, which names no tag at all", "Hello there".to_string()),
        (
            "a block nested inside a block, both closed",
            "{{#if vip}}{{#each items}}one{{/each}}{{/if}}".to_string(),
        ),
    ]
}

/// RULE: every part a create carries is compiled, so a part the renderer cannot parse is refused
/// as the modelled `InvalidTemplate` and nothing is recorded — whichever member carries it.
#[tokio::test]
async fn a_part_the_renderer_cannot_compile_is_refused_by_the_create() {
    let router = emulator();
    for (index, (case, part)) in uncompilable_parts().into_iter().enumerate() {
        for member in Part::every() {
            let case = format!("{case} in {}", member.member());
            let name = format!("uncompilable-{index}-{member:?}");
            let content = Content::whole().with(member, &part);
            let (status, body) = write_template(&router, "CreateTemplate", &name, &content).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for a part that does not compile, got \
                 {status} with {body}"
            );
            let (code, message) = error_envelope(&body);
            assert_eq!(
                code.as_deref(),
                Some("InvalidTemplate"),
                "case {case:?}: expected the modelled InvalidTemplate, got {body}"
            );
            assert_eq!(
                message.as_deref(),
                Some(COMPILATION_FAILED),
                "case {case:?}: expected the compilation refusal, got {message:?}"
            );
            holds_no_template(&router, &case, &name).await;
        }
    }
}

/// RULE: the same constructs written closed are recorded, and every part reads back as sent —
/// so the refusal above is about the parse and not about the language.
#[tokio::test]
async fn a_part_the_renderer_parses_is_recorded_and_reads_back_as_sent() {
    let router = emulator();
    for (index, (case, part)) in compilable_parts().into_iter().enumerate() {
        for member in Part::every() {
            let case = format!("{case} in {}", member.member());
            let name = format!("compilable-{index}-{member:?}");
            let content = Content::whole().with(member, &part);
            create_template(&router, &case, &name, &content).await;
            let reported = reported_template(&router, &case, &name).await;
            assert_eq!(
                reported,
                (
                    Some(name.clone()),
                    content.subject.clone(),
                    content.text.clone(),
                    content.html.clone()
                ),
                "case {case:?}: the recorded template must report the parts that were sent"
            );
        }
    }
}

/// RULE: a part this service does not PARSE is not a part the parse REJECTED — a part past the
/// counts that bound a parse is recorded as sent, and the rendering that must parse it is what
/// refuses it (`ses_test_render_template.rs`).
#[tokio::test]
async fn a_part_past_the_bounds_a_parse_is_made_within_is_recorded() {
    let router = emulator();
    // Each row is past one of the two counts a parse is made within AND carries a construct the
    // parse rejects, so nothing but the bound can explain the create being accepted.
    let rows: [(&str, String); 2] = [
        (
            "more tags than one part may write, with a block left open",
            format!("{}{{{{#if vip}}}}gold", "{{flag}}".repeat(2_000)),
        ),
        (
            "more parentheses than one part may carry, with a block left open",
            format!("{}{{{{#if vip}}}}gold", "(".repeat(300)),
        ),
    ];
    for (index, (case, part)) in rows.iter().enumerate() {
        let name = format!("past-the-parse-bounds-{index}");
        let content = Content::whole().with(Part::Text, part);
        create_template(&router, case, &name, &content).await;
        let reported = reported_template(&router, case, &name).await;
        assert_eq!(
            reported,
            (
                Some(name.clone()),
                content.subject.clone(),
                content.text.clone(),
                content.html.clone()
            ),
            "case {case:?}: the part must be recorded exactly as it was sent"
        );
    }
}

/// RULE: an update is compiled the same way, and a refused one leaves the stored template
/// exactly as it was — while an update whose parts parse replaces the content.
#[tokio::test]
async fn a_refused_update_leaves_the_stored_template_exactly_as_it_was() {
    let router = emulator();
    let name = "updated";
    let stored = Content::whole();
    create_template(&router, "the stored template", name, &stored).await;
    let as_stored = (
        Some(name.to_string()),
        stored.subject.clone(),
        stored.text.clone(),
        stored.html.clone(),
    );

    for (case, part) in uncompilable_parts() {
        for member in Part::every() {
            let case = format!("{case} in {}", member.member());
            let content = Content::whole().with(member, &part);
            let (status, body) = write_template(&router, "UpdateTemplate", name, &content).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 from UpdateTemplate, got {status} with {body}"
            );
            let (code, message) = error_envelope(&body);
            assert_eq!(
                code.as_deref(),
                Some("InvalidTemplate"),
                "case {case:?}: expected the modelled InvalidTemplate, got {body}"
            );
            assert_eq!(
                message.as_deref(),
                Some(COMPILATION_FAILED),
                "case {case:?}: expected the compilation refusal, got {message:?}"
            );
            let reported = reported_template(&router, &case, name).await;
            assert_eq!(
                reported, as_stored,
                "case {case:?}: a refused update must leave the stored template alone"
            );
        }
    }

    // And the same update with the block closed replaces the content, so nothing above left the
    // template unwritable.
    let repaired = Content::whole().with(Part::Text, "{{#if vip}}gold member{{/if}}");
    let (status, body) = write_template(&router, "UpdateTemplate", name, &repaired).await;
    assert_eq!(
        status, 200,
        "case the repaired update: expected 200, got {status} with {body}"
    );
    let reported = reported_template(&router, "the repaired update", name).await;
    assert_eq!(
        reported,
        (
            Some(name.to_string()),
            repaired.subject.clone(),
            repaired.text.clone(),
            repaired.html.clone()
        ),
        "case the repaired update: the stored template must report the replaced parts"
    );
}

/// RULE: a template has to carry at least one BODY part — a subject line alone is content no
/// message could be composed from — so such a write is refused and records nothing, while the
/// identical write carrying either body is recorded.
#[tokio::test]
async fn a_template_carrying_no_body_part_is_refused_and_records_nothing() {
    let router = emulator();
    // The rows differ in the subject line the request carries, which is the member the rule is
    // NOT about: the refusal is the same whatever it holds.
    let subjects = [
        "Hello",
        "Your receipt {{name}}",
        "Grüße, 你好 🎉",
        "5 < 6 & \"quoted\"",
        " ",
    ];
    for (index, subject) in subjects.iter().enumerate() {
        let case = format!("a subject line alone: {subject:?}");
        let name = format!("no-body-{index}");
        let content = Content {
            subject: Some((*subject).to_string()),
            ..Content::default()
        };
        let (status, body) = write_template(&router, "CreateTemplate", &name, &content).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a template with no body part, got {status} \
             with {body}"
        );
        let (code, message) = error_envelope(&body);
        assert_eq!(
            code.as_deref(),
            Some("InvalidParameterValue"),
            "case {case:?}: expected InvalidParameterValue, got {body}"
        );
        assert_eq!(
            message.as_deref(),
            Some("Template must specify at least one of the parts."),
            "case {case:?}: expected the missing-parts refusal, got {message:?}"
        );
        holds_no_template(&router, &case, &name).await;

        // The identical request carrying either body part is recorded, so the refusal is about
        // the bodies and nothing else.
        for (body_case, with_body) in [
            ("the text part added", content.clone().with(Part::Text, "A body.")),
            (
                "the HTML part added",
                content.clone().with(Part::Html, "<p>A body.</p>"),
            ),
        ] {
            let name = format!("{name}-{}", with_body.text.is_some());
            create_template(&router, body_case, &name, &with_body).await;
            let reported = reported_template(&router, body_case, &name).await;
            assert_eq!(
                reported,
                (
                    Some(name.clone()),
                    with_body.subject.clone(),
                    with_body.text.clone(),
                    with_body.html.clone()
                ),
                "case {case:?} with {body_case}: the recorded template must report its parts"
            );
        }
    }

    // An UPDATE that would leave the stored template carrying no body is refused the same way,
    // and leaves the stored template alone: the rule belongs to the `Template` shape both
    // operations carry.
    let name = "kept";
    let stored = Content::whole();
    create_template(&router, "the stored template", name, &stored).await;
    let bodyless = Content {
        subject: Some("Only a subject now".to_string()),
        ..Content::default()
    };
    let (status, body) = write_template(&router, "UpdateTemplate", name, &bodyless).await;
    assert_eq!(
        status, 400,
        "case the body-less update: expected HTTP 400, got {status} with {body}"
    );
    let (code, message) = error_envelope(&body);
    assert_eq!(
        (code.as_deref(), message.as_deref()),
        (
            Some("InvalidParameterValue"),
            Some("Template must specify at least one of the parts.")
        ),
        "case the body-less update: expected the missing-parts refusal, got {body}"
    );
    let reported = reported_template(&router, "the body-less update", name).await;
    assert_eq!(
        reported,
        (
            Some(name.to_string()),
            stored.subject.clone(),
            stored.text.clone(),
            stored.html.clone()
        ),
        "case the body-less update: a refused update must leave the stored template alone"
    );
}

/// One spelling of a reference to the partial `partial`, as a template writes it.
type Reference = fn(&str) -> String;

/// RULE: a partial a recorded template names is one no rendering of it resolves, so the
/// rendering reports the modelled `InvalidTemplate` NAMING the partial — the create that stored
/// the reference is itself accepted, and the template renders again once it is gone.
#[tokio::test]
async fn a_partial_no_rendering_resolves_is_reported_as_an_invalid_template_naming_it() {
    let router = emulator();
    // The rows differ along what the rule generalises over: the spelling of the reference (an
    // expression and a block), the partial's own name, and which part of the template names it.
    let references: Vec<(&str, Reference)> = vec![
        ("a partial expression", |partial| format!("{{{{> {partial}}}}}")),
        ("a partial block", |partial| {
            format!("{{{{#> {partial}}}}}fallback{{{{/{partial}}}}}")
        }),
    ];
    let partials = ["nopart", "header", "a_partial-9"];
    for (index, (reference_case, reference)) in references.iter().enumerate() {
        for partial in partials {
            for member in Part::every() {
                let case =
                    format!("{reference_case} naming {partial:?} in {}", member.member());
                let name = format!("partial-{index}-{partial}-{member:?}");
                let names_the_partial = format!("Hi {{{{guest}}}} {}", reference(partial));
                let content = Content::whole().with(member, &names_the_partial);
                // The reference itself is stored: a partial is part of the language, so the
                // create that writes one is accepted.
                create_template(&router, &case, &name, &content).await;

                let (status, body) = call(
                    &router,
                    "TestRenderTemplate",
                    &[
                        field("TemplateName", &name),
                        field("TemplateData", r#"{"guest":"Ada"}"#),
                    ],
                )
                .await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 rendering a template naming an \
                     unresolvable partial, got {status} with {body}"
                );
                let (code, message) = error_envelope(&body);
                assert_eq!(
                    code.as_deref(),
                    Some("InvalidTemplate"),
                    "case {case:?}: expected the template fault rather than a rendering-data \
                     one, got {body}"
                );
                assert_eq!(
                    message.as_deref(),
                    Some(format!("Invalid template: Unknown partial <{partial}>").as_str()),
                    "case {case:?}: expected the refusal to name the partial, got {message:?}"
                );

                // With the reference gone the same template renders, so the refusal is about
                // the partial and nothing else.
                let (status, body) =
                    write_template(&router, "UpdateTemplate", &name, &Content::whole()).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 replacing the content, got {status} with {body}"
                );
                let (status, body) = call(
                    &router,
                    "TestRenderTemplate",
                    &[
                        field("TemplateName", &name),
                        field("TemplateData", r#"{"guest":"Ada"}"#),
                    ],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the template to render once the partial is gone, \
                     got {status} with {body}"
                );
            }
        }
    }
}
