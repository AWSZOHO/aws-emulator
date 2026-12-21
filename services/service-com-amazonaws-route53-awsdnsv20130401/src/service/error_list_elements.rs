// SPDX-License-Identifier: CC0-1.0

//! The element each ENTRY of a list member of an error document is written under.
//!
//! A `restXml` error document carries the members of the error shape the service raised, and a
//! member holding a LIST is written as a wrapper element holding one element per entry. The
//! entry's element name is the model's: Smithy's default is `member`, and a model renames it
//! with `@xmlName` on the list's own member — which is what this model does for the list both
//! record-set-protection batch refusals carry
//! (`smithy_query(query="shape",shape="ProtectionErrors")`). A client reads the entries by the
//! name its own copy of the model gives them, so an entry written under the default name is
//! one the client cannot reach at all.
//!
//! Where the name BELONGS is the vendored error serializer
//! (`aws_smithy_schema_server::rest_xml`'s `serialize_error_wrapped`, which writes an error's
//! members through the schema the error shape's codegen built). That codegen carries a list
//! member's modelled entry name for every OTHER shape of a model and not for an error shape,
//! so an error's list entries come off it under the Smithy default while the identical list in
//! an output shape comes off it correctly. The vendored tree is READ-ONLY from this crate —
//! nothing under it may be edited from here — so the name is put on the finished document
//! instead, the same place and for the same reason as the envelope element beside `Error`
//! ([`super::envelope`]), and both halves of this seam go away once that codegen carries it.

use aws_smithy_runtime_api::http::Response as RtResponse;

/// Smithy's default name for a list's entry, which the vendored error serializer writes every
/// entry of an error's list member under.
const DEFAULT_ENTRY_ELEMENT: &str = "member";

/// The lowest status an error document is answered under: below it a response is a success and
/// carries no error shape's members at all.
const FIRST_ERROR_STATUS: u16 = 400;

/// One list member of an error shape this model declares: the element the member occupies, and
/// the element the model names each of its entries by.
struct ListedEntries {
    /// The error member's own element, the wrapper the entries sit inside.
    member: &'static str,
    /// The element one entry occupies, from the `@xmlName` on the list's member.
    entry: &'static str,
}

/// Every list member of an error shape of this model whose entries the model names.
///
/// ONE list is declared across this model's error shapes: `ProtectionErrors`, carried by
/// `ProtectionAlreadyExists$Errors` and `InvalidResourceRecordSetProtectionBatch$Errors` —
/// the entries of a refused record-set-protection batch — whose member carries
/// `@xmlName: ProtectionError`
/// (`smithy_query(query="shape",shape="ProtectionErrors",model_path="services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json")`).
/// A list whose member the model leaves unnamed belongs in no row: the default IS its name.
const MODELLED_ENTRIES: &[ListedEntries] = &[ListedEntries {
    member: "Errors",
    entry: "ProtectionError",
}];

/// `body` with the entries of `listed`'s member written under the element the model names
/// them by, or `None` when it carries no entry written under the default name.
///
/// Only the inside of the member's own element is rewritten, so an element of that name
/// anywhere else in the document — and every other byte of it — is left exactly as the
/// serializer wrote it. A value a list entry carries cannot be mistaken for an element,
/// because the serializer escapes `<` in text.
fn with_entry_element(body: &str, listed: &ListedEntries) -> Option<String> {
    let open = format!("<{}>", listed.member);
    let close = format!("</{}>", listed.member);
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    let mut renamed = false;
    while let Some(at) = rest.find(&open) {
        let inside_at = at + open.len();
        let Some(length) = rest[inside_at..].find(&close) else {
            break;
        };
        let inside_end = inside_at + length;
        out.push_str(&rest[..inside_at]);
        let (rewritten, changed) = renamed_entries(&rest[inside_at..inside_end], listed.entry);
        out.push_str(&rewritten);
        renamed |= changed;
        rest = &rest[inside_end..];
    }
    out.push_str(rest);
    renamed.then_some(out)
}

/// The inside of one list member's element with every entry element renamed to `entry`, and
/// whether anything was renamed.
fn renamed_entries(inside: &str, entry: &str) -> (String, bool) {
    let rewritten = inside
        .replace(
            &format!("<{DEFAULT_ENTRY_ELEMENT}/>"),
            &format!("<{entry}/>"),
        )
        .replace(&format!("<{DEFAULT_ENTRY_ELEMENT}>"), &format!("<{entry}>"))
        .replace(
            &format!("</{DEFAULT_ENTRY_ELEMENT}>"),
            &format!("</{entry}>"),
        );
    let changed = rewritten != inside;
    (rewritten, changed)
}

/// The document `resp` should carry so each entry of an error's list member is named the way
/// the model names it, or `None` when there is nothing to rename: the response is a success,
/// its body is not in memory or not UTF-8, or every entry is already named that way.
fn stated_body(resp: &RtResponse) -> Option<String> {
    if resp.status().as_u16() < FIRST_ERROR_STATUS {
        return None;
    }
    let body = std::str::from_utf8(resp.body().bytes()?).ok()?;
    let mut stated: Option<String> = None;
    for listed in MODELLED_ENTRIES {
        let reading = stated.as_deref().unwrap_or(body);
        if let Some(rewritten) = with_entry_element(reading, listed) {
            stated = Some(rewritten);
        }
    }
    stated
}

/// `resp` with every entry of an error's list member named the way the model names it.
///
/// Idempotent, and applied to EVERY response: one that carries no such entry — every success,
/// and every failure whose shape declares no list — keeps its document byte for byte.
#[must_use]
pub fn with_modelled_entry_elements(resp: RtResponse) -> RtResponse {
    match stated_body(&resp) {
        Some(body) => super::envelope::with_body(resp, body),
        None => resp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A refusal document carrying `inside` as the whole of its `Errors` member.
    fn refusal(inside: &str) -> String {
        format!(
            "<ErrorResponse><Error><Type>Sender</Type><Code>ProtectionAlreadyExists</Code>\
             <Message>1 of the requested RRSet protection changes failed</Message>\
             <Errors>{inside}</Errors></Error></ErrorResponse>"
        )
    }

    /// One entry written under the Smithy default name.
    const DEFAULT_ENTRY: &str = "<member><RecordName>held.example.com.</RecordName>\
                                 <RecordType>TXT</RecordType><Code>ProtectionAlreadyExists</Code>\
                                 <Message>A protection already exists for this record</Message>\
                                 </member>";

    /// The same entry under the name the model gives it.
    const MODELLED_ENTRY: &str =
        "<ProtectionError><RecordName>held.example.com.</RecordName>\
         <RecordType>TXT</RecordType><Code>ProtectionAlreadyExists</Code>\
         <Message>A protection already exists for this record</Message></ProtectionError>";

    /// Every entry of the list is renamed, however many there are, and renaming twice renames
    /// once.
    #[test]
    fn every_entry_is_named_the_way_the_model_names_it() {
        for count in [1usize, 2, 5] {
            let case = format!("{count} entries");
            let sent = refusal(&DEFAULT_ENTRY.repeat(count));
            let want = refusal(&MODELLED_ENTRY.repeat(count));
            let stated = with_entry_element(&sent, &MODELLED_ENTRIES[0]);
            assert_eq!(
                stated.as_deref(),
                Some(want.as_str()),
                "case {case:?}: expected every entry under the modelled element, got {stated:?}"
            );
            assert_eq!(
                with_entry_element(&want, &MODELLED_ENTRIES[0]),
                None,
                "case {case:?}: a document already naming its entries is left alone"
            );
        }
    }

    /// An element of the entry's default name OUTSIDE the list member is not an entry of it,
    /// and an empty entry element is still an entry.
    #[test]
    fn only_the_entries_inside_the_list_member_are_renamed() {
        let outside = "<ErrorResponse><Error><Message>&lt;member&gt;</Message>\
                       <Other><member>x</member></Other></Error></ErrorResponse>";
        assert_eq!(
            with_entry_element(outside, &MODELLED_ENTRIES[0]),
            None,
            "case \"no Errors member at all\": nothing outside the list member is renamed"
        );
        let empty = refusal("<member/>");
        assert_eq!(
            with_entry_element(&empty, &MODELLED_ENTRIES[0]).as_deref(),
            Some(refusal("<ProtectionError/>").as_str()),
            "case \"an entry with no members\": an empty entry element is an entry"
        );
    }

    /// A SUCCESS is never an error document, whatever its own elements are named.
    #[test]
    fn a_success_keeps_its_document() {
        for status in [200u16, 201, 204, 399] {
            let resp = RtResponse::new(
                status.try_into().expect("the status must build"),
                SdkBody::from(refusal(DEFAULT_ENTRY)),
            );
            assert_eq!(
                stated_body(&resp),
                None,
                "case {status}: a response below the first error status is left alone"
            );
        }
    }
}
