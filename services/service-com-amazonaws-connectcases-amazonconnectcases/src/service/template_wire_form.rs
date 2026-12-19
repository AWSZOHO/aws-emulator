// SPDX-License-Identifier: CC0-1.0

//! The `GetTemplate` success body as Amazon Connect Cases' own wire carries it: the one
//! member its answer renders that this checkout's Smithy model does not declare.
//!
//! # The gap this closes
//!
//! The model a service crate is generated from is a SNAPSHOT of the API, and the live wire
//! has moved past it here. Beside the members the model declares
//! (`smithy_query(query="shape",shape="GetTemplateResponse")` lists `templateId`,
//! `templateArn`, `name`, `description`, `layoutConfiguration`, `requiredFields`, `tags`,
//! `status`, `deleted`, `createdTime`, `lastModifiedTime`, `rules` and
//! `tagPropagationConfigurations`), a read of a template answers `defaultValues` — the field
//! values a case created from the template starts with.
//!
//! It is on EVERY read of a template, as the empty list for a template that starts a case
//! with no value: no operation this service models writes a template default value
//! (`defaultValues` appears nowhere in the model, so neither `CreateTemplate` nor
//! `UpdateTemplate` takes one), so what a stored template holds is nothing and what every
//! read reports is `[]`. A client that iterates the member never has to tell an absent one
//! from an empty list — the same shape this service's answers already give `rules` and
//! `tagPropagationConfigurations`.
//!
//! # Where it is applied
//!
//! A member the model does not declare cannot be a field of a generated shape, so it cannot
//! be written from the handler or through the schema serializer. It is written HERE instead,
//! over the body the framework's own serializer just wrote, by the layer this one operation
//! is served behind ([`crate::service::body_door`]). Nothing else about the response changes:
//! the status, the headers and every other byte of the body stay as the renderer wrote them,
//! and a failure — a template nothing is stored under, a refused request — is left exactly as
//! its own path answered it.
//!
//! The rewrite ITSELF is not this module's: the body is read and written back value by value
//! through the shared plumbing every service whose wire carries an unmodelled member rewrites
//! a rendered success body with ([`service_common::success_body_members`]), so every value the
//! renderer wrote is written back byte for byte. What this module states is WHICH member the
//! wire carries and what it holds.
//!
//! REMOVE this layer when the model is refreshed to a snapshot that declares the member: it
//! is then a field of the output shape like every other, and
//! `tests/all/response_and_refusal_fidelity.rs` pins the wire form either way.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::service_common::success_body_members::{with_rewritten_success_body, RawObject};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// `defaultValues` — the field values a case created from the template starts with.
const DEFAULT_VALUES_MEMBER: &str = "defaultValues";

/// `templateId` — the member every answer of this read carries, which is what says the body
/// IS a read of a template rather than something else this layer was handed.
const TEMPLATE_ID_MEMBER: &str = "templateId";

/// The value the member holds on every read: the empty list, because no operation this
/// service models writes a template default value (see the module header).
const NO_DEFAULT_VALUES: &str = "[]";

/// `body` as this service sends it for one read of a template, or `None` when this rule owns
/// nothing about it: a body that is not a JSON object, one that reports no template, or one
/// that already carries the member.
#[must_use]
pub(super) fn served_success_body(body: &[u8]) -> Option<Vec<u8>> {
    let mut object: RawObject = ::serde_json::from_slice(body).ok()?;
    if !object.contains_key(TEMPLATE_ID_MEMBER) || object.contains_key(DEFAULT_VALUES_MEMBER) {
        return None;
    }
    let empty = ::serde_json::from_str(NO_DEFAULT_VALUES).ok()?;
    object.insert(DEFAULT_VALUES_MEMBER.to_string(), empty);
    ::serde_json::to_vec(&object).ok()
}

/// The layer one read of a template is served behind: it runs the operation it wraps — the
/// front door and, behind it, the whole deserialize → validate → handle → serialize walk,
/// with every status, code, message and body byte the framework renders — and then answers
/// the success it rendered as this service's wire carries it ([`served_success_body`]).
pub struct ServedTemplate<Inner> {
    inner: Inner,
}

impl<Inner> ServedTemplate<Inner> {
    /// Serve `inner` and answer what it rendered as this service's wire carries it.
    pub const fn new(inner: Inner) -> Self {
        Self { inner }
    }
}

impl<Inner: ErasedOperation> ErasedOperation for ServedTemplate<Inner> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let resp = self.inner.run(svc, req, ctx).await;
            with_rewritten_success_body(resp, served_success_body)
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The schemes of the operation this layer serves: a wrapper cannot weaken what the
        // model declares for it.
        self.inner.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    //! The rewriting rule, driven on bodies built by hand. The wire behaviour it adds up to —
    //! which members a read of a template answers, over the operation's own wire — is
    //! `tests/all/response_and_refusal_fidelity.rs`.

    use super::*;
    use ::serde_json::Value;

    /// RULE: every read of a template answers `defaultValues`, as the empty list. The rows
    /// differ along what else the rendered body carries — the members a bare template
    /// reports, a template with tags, required fields and case rules, and a body whose
    /// member order the renderer chose differently.
    #[test]
    fn every_read_of_a_template_answers_the_default_values_member() {
        let rows: [(&str, &str); 3] = [
            (
                "a bare template",
                r#"{"templateId":"t-1","templateArn":"arn:aws:cases:us-east-1:000000000000:domain/d-1/template/t-1","name":"a template","status":"Active","deleted":false,"rules":[],"tagPropagationConfigurations":[]}"#,
            ),
            (
                "a template carrying everything a read reports",
                r#"{"templateId":"t-2","templateArn":"arn","name":"n","description":"d","layoutConfiguration":{"defaultLayout":"l-1"},"requiredFields":[{"fieldId":"title"}],"tags":{"team":"support"},"status":"Inactive","deleted":true,"createdTime":"2026-01-02T03:04:05.000Z","lastModifiedTime":"2026-01-02T03:04:05.000Z","rules":[],"tagPropagationConfigurations":[]}"#,
            ),
            (
                "a body whose templateId the renderer wrote last",
                r#"{"name":"n","status":"Active","deleted":false,"templateId":"t-3"}"#,
            ),
        ];

        for (case, body) in rows {
            let rewritten = served_success_body(body.as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: expected a rewritten body"));
            let document: Value =
                ::serde_json::from_slice(&rewritten).expect("the rewritten body is JSON");
            let reported = document.get(DEFAULT_VALUES_MEMBER);
            assert_eq!(
                reported,
                Some(&::serde_json::json!([])),
                "case {case:?}: expected defaultValues [], got {reported:?} in {document}"
            );
            // Every member the renderer wrote is still there, with the value it wrote.
            let rendered: Value =
                ::serde_json::from_slice(body.as_bytes()).expect("the rendered body is JSON");
            for (member, value) in rendered.as_object().expect("an object") {
                assert_eq!(
                    document.get(member),
                    Some(value),
                    "case {case:?}: expected {member} written back as {value}, got \
                     {document}"
                );
            }
        }
    }

    /// Nothing to rewrite: a body that reports no template, one that already carries the
    /// member, and one that is not JSON at all.
    #[test]
    fn a_body_this_rule_does_not_own_is_left_alone() {
        for (case, body) in [
            ("no template reported", r#"{"templates":[]}"#),
            (
                "already served",
                r#"{"templateId":"t-1","defaultValues":[{"id":"title"}]}"#,
            ),
            ("not JSON", "<Error/>"),
        ] {
            assert!(
                served_success_body(body.as_bytes()).is_none(),
                "case {case:?}: the body must be left alone"
            );
        }
    }
}
