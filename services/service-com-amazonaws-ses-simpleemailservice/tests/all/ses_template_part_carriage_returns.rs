// SPDX-License-Identifier: CC0-1.0

//! A template part is recorded and reported BYTE FOR BYTE, carriage returns included, end to
//! end over the wire.
//!
//! Every call here goes through `MultiServiceRouter::dispatch`, so each one is a real awsQuery
//! request: form-urlencoded body in, XML out. What is asserted is the RULE over a SET of inputs
//! rather than one recorded request: `CreateTemplate` stores each part as it was sent and
//! `GetTemplate` reports exactly the parts the template holds, so a part sent with `\r\n` line
//! endings reads back with `\r\n` — the line endings a MIME body is built from, which a client
//! that reads a template, edits it and writes it back would otherwise lose.
//!
//! A carriage return cannot travel as ITSELF in an XML document: a conforming reader normalises
//! a literal one in character data before the parse, so the document has to spell it as the
//! numeric character reference `&#xD;` for a client to read one back. Both halves are asserted
//! here — the reference in the document the emulator wrote, and the value a reader of that
//! document therefore sees.

use crate::harness::{call, element, emulator, field, xml_text, Field};
use smithy_server_runtime::MultiServiceRouter;

/// How a carriage return has to be spelled in a document for a reader to deliver one.
const CARRIAGE_RETURN_REFERENCE: &str = "&#xD;";

/// One `CreateTemplate` call carrying all three parts.
async fn create_template(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    subject: &str,
    text: &str,
    html: &str,
) {
    let params: Vec<Field> = vec![
        field("Template.TemplateName", name),
        field("Template.SubjectPart", subject),
        field("Template.TextPart", text),
        field("Template.HtmlPart", html),
    ];
    let (status, body) = call(router, "CreateTemplate", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CreateTemplate, got {status} with {body}"
    );
}

/// RULE: every part reads back exactly as it was sent, whatever line endings it carries.
#[tokio::test]
async fn a_part_carrying_carriage_returns_reads_back_with_them() {
    let router = emulator();
    // The rows differ along what the rule generalises over: where the carriage returns sit and
    // what they are paired with — CRLF line endings, a lone CR, a CR at each end, consecutive
    // ones, the blank line a header block ends with, and a part with no CR at all as the
    // control.
    let cases: [(&str, &str); 7] = [
        ("one CRLF line ending", "Hello {{who}},\r\nyour order {{order}} ships today."),
        (
            "several CRLF line endings",
            "Dear {{who}},\r\n\r\nYour order {{order}} ships today.\r\n\r\nThanks.",
        ),
        ("a lone carriage return", "Hello {{who}},\rand welcome."),
        ("a carriage return at each end", "\rbody\r"),
        ("consecutive carriage returns", "a\r\r\rb"),
        (
            "a header block of CRLF lines",
            "Subject: {{order}}\r\nX-Note: none\r\n\r\nthe body",
        ),
        ("line feeds alone, the control", "Hello {{who}},\nand welcome."),
    ];
    for (index, (case, part)) in cases.iter().enumerate() {
        let name = format!("crlf-{index}");
        // The same text in every part, so the rule is asserted over each member of `Template`.
        create_template(&router, case, &name, part, part, part).await;

        let (status, body) =
            call(&router, "GetTemplate", &[field("TemplateName", name.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetTemplate, got {status} with {body}"
        );
        // Every carriage return the part holds is spelled as the reference in the document, and
        // none travels raw: a raw one would reach the client as a line feed.
        let expected_references = part.matches('\r').count();
        assert_eq!(
            body.matches(CARRIAGE_RETURN_REFERENCE).count(),
            expected_references * 3,
            "case {case:?}: expected each carriage return of each of the three parts written as \
             {CARRIAGE_RETURN_REFERENCE}, got {body:?}"
        );
        assert!(
            !body.contains('\r'),
            "case {case:?}: no carriage return may travel raw, got {body:?}"
        );

        // And the value a reader of that document sees is the part as it was sent.
        let template = element(&body, "Template").unwrap_or_else(|| {
            panic!("case {case:?}: GetTemplate must report a Template, got {body}")
        });
        for member in ["SubjectPart", "TextPart", "HtmlPart"] {
            let read = element(&template, member).map(|text| xml_text(&text));
            assert_eq!(
                read.as_deref(),
                Some(*part),
                "case {case:?}: expected {member} to read back as it was sent, got {read:?}"
            );
        }
    }
}
