// SPDX-License-Identifier: CC0-1.0

//! How this front door reads the value of every BLOB request parameter: as the base64 text an
//! ec2Query request carries a blob member's bytes as, refusing a value no blob can be read out of
//! in EC2's own words.
//!
//! ## The rule this implements
//!
//! A request whose parameter carries text the base64 codec cannot read is refused
//! `InvalidParameterValue` — the code an EC2 client branches on for a parameter it has to fix —
//! with the sentence EC2 words for that class, `Value for parameter <Member> is invalid. Character
//! sets beyond ASCII are not supported.`
//! ([`crate::state::unreadable_blob_parameter_message`]). The framework's own reader answers such
//! a body under a code of its own (`MalformedInput`) and reports the DECODER's diagnostic as the
//! message, which tells a caller the transport failed rather than which parameter it has to fix,
//! so the value is read here first.
//!
//! RECORDED, including for a value that is all ASCII: an import whose public key material was the
//! key's own OpenSSH line sent without being encoded — ASCII text that is no base64 — is answered
//! that same sentence. So the class the sentence belongs to is "a blob parameter the service could
//! not read", and the screen is keyed on READABILITY rather than on whether the value happened to
//! carry a character beyond ASCII; the base64 alphabet being ASCII is what EC2's wording states
//! about the text it does take. [`crate::state::unreadable_blob_parameter_message`] records that
//! reading beside the sentence.
//!
//! The rule is about the VALUE and the member's declared TYPE, not about any one operation or
//! member: every member of this model the request writes a blob under AT THE TOP LEVEL of the
//! input is read this way, so an operation added later needs nothing here. A value the request
//! writes at a deeper position keeps the framework's own reading, for the reason
//! [`super::integer_parameters`] states for the integer screen beside this one: the TYPE of a
//! nested position is not resolvable from the input schema at all.
//!
//! ## How the refusal reaches the caller's words
//!
//! Exactly as the integer screen's does: the value is reported as the structural violation it
//! is, under the form it failed ([`crate::state::BASE64_PARAMETER_FORM`]), and the wording side
//! ([`super::parameter_refusals`]) answers EC2's sentence for that form.
//!
//! ## What it costs a request it is not about
//!
//! One pass over the request's parameters, resolving each name against the input shape's own
//! members — the walk the screens beside this one already make — and a decode only of the values
//! written under a blob member, which the framework's reader decodes again anyway.

use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::{Violation, ViolationKind};
use aws_smithy_runtime_api::http::Request as RtRequest;

/// The violation the first blob parameter of `request` that no blob can be read out of earns,
/// or `None` when every value the request writes under a blob member reads.
///
/// EC2 reports ONE parameter at a time, so the first value at fault is the whole refusal.
///
/// The violation carries NO value: EC2's sentence for this class names the parameter and not the
/// bytes the caller sent, so nothing of the request is held for the wording side to echo.
pub fn unreadable_blob(request: &RtRequest, input_schema: &Schema) -> Option<Violation> {
    super::request_parameters::request_parameters(
        request,
        super::request_parameters::MAX_PARAMETERS_READ,
    )
    .find_map(|(name, value)| {
        let member = blob_member(input_schema, &name)?;
        if crate::state::blob_parameter_is_readable(&value) {
            return None;
        }
        Some(Violation {
            // The member as the constraint walk paths one — lowerCamel — so the wording side
            // reads this violation exactly as it reads the framework's own.
            path: ::aws_smithy_schema_server::constraints::path::member(member),
            kind: ViolationKind::Pattern(crate::state::BASE64_PARAMETER_FORM.to_string()),
            value: None,
            sensitive: false,
        })
    })
}

/// The MEMBER NAME `key` names, when it names a member of `input_schema` the model declares as
/// a BLOB; `None` for every other key.
///
/// Only a key naming a member of the input shape ITSELF resolves, for the reason
/// [`super::integer_parameters`] states: a key naming a position inside a member does not
/// resolve to a TYPE from this schema at all.
fn blob_member<'a>(input_schema: &'a Schema, key: &str) -> Option<&'a str> {
    if key.contains('.') {
        return None;
    }
    let member = input_schema
        .members()
        .iter()
        .find(|member| super::member_is_named(member, key))?;
    (member.shape_type() == ShapeType::Blob)
        .then(|| member.member_name())
        .flatten()
}
