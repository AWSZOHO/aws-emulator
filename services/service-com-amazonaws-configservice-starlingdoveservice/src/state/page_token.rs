// SPDX-License-Identifier: CC0-1.0

//! The opaque page tokens this service's paged reads issue, and the keys they carry.
//!
//! A `NextToken` is opaque, and the only thing that makes a value one is that this
//! service ISSUED it FOR THAT LISTING, so every token here travels inside the same
//! envelope — a tag and a check value over the key and over the paged read that issued it —
//! and anything else is refused as a token this read did not issue. One codec per key
//! SHAPE, all of them built on the one envelope, so no paged read can disagree with
//! another about what a token of this service looks like, and no read takes another read's
//! token for a page of its own.
//!
//! The listing a token belongs to is named by the operation that issued it (its
//! `Operation::NAME`), so two reads that resume at keys of the same shape still hand out
//! tokens only they accept.

use super::*;

/// Encode the key the next page of a paged read should resume at as an opaque
/// `NextToken`, with the base64 codec the framework already carries. Every paged read
/// of this service pages over its store's own key ordering, so one codec serves them
/// all.
///
/// The key travels inside an ENVELOPE this service can recognise again: the tag
/// [`PAGE_TOKEN_TAG`] and a check value over the key ([`page_token_check`]). A page token
/// is opaque, and the only thing that makes a value one is that this service ISSUED it, so
/// a token has to carry the evidence of that with it — a key wrapped in nothing would make
/// every base64 string a page of every paged read.
///
/// `listing` names WHICH paged read issued the token, and is part of what the envelope's
/// check value accounts for: a token is a position in ONE listing, so the token one read
/// hands out is not a page of another read, however alike the two keys are
/// ([`decode_page_token`] refuses it).
pub fn encode_page_token(listing: &str, resume_at: &str) -> String {
    ::aws_smithy_types::base64::encode(format!(
        "{PAGE_TOKEN_TAG}{:016x}{PAGE_TOKEN_SEPARATOR}{resume_at}",
        page_token_check(listing, resume_at)
    ))
}

/// What the envelope of a token this service issued opens with, so a value of any other
/// form is not one of ours whatever it decodes to.
const PAGE_TOKEN_TAG: &str = "config-page-1:";

/// What separates the envelope's check value from the key it is taken over. The check is
/// written as a fixed run of hexadecimal characters, so the first occurrence ends it and a
/// key carrying this byte still splits unambiguously.
const PAGE_TOKEN_SEPARATOR: char = ':';

/// The check value the envelope of `resume_at` carries: a digest of the key under the
/// tag and the `listing` that issued it, so a value that was not built by
/// [`encode_page_token`] for THAT listing cannot carry the one that belongs to the key it
/// claims.
///
/// It makes the token UNFORGEABLE-ENOUGH for the two questions a paged read asks of it —
/// did this service issue it, and did THIS listing issue it — and nothing else: a token is
/// a position in a listing, not a credential, so the digest is the standard library's own
/// hasher rather than a keyed cryptographic one.
fn page_token_check(listing: &str, resume_at: &str) -> u64 {
    use ::std::hash::{Hash as _, Hasher as _};
    let mut hasher = ::std::collections::hash_map::DefaultHasher::new();
    PAGE_TOKEN_TAG.hash(&mut hasher);
    listing.hash(&mut hasher);
    resume_at.hash(&mut hasher);
    hasher.finish()
}

/// How Config words `InvalidNextTokenException` for a `NextToken` it did not issue.
///
/// FIXED, and it carries NO part of the request: the token the caller sent is not
/// echoed back. The token is opaque, so the only thing a caller can learn from the
/// refusal is that the value is not a page of this query, and the page it should resume
/// from is the one the previous response handed it.
///
/// It is not every paged read's wording: `DescribeRemediationExecutionStatus` answers
/// the same error code with its `message` member absent altogether, so that handler
/// populates no message rather than reaching for this sentence.
pub const INVALID_NEXT_TOKEN_MESSAGE: &str = "The nextToken provided is invalid";

/// The key a `NextToken` the `listing` read issued resumes at, or `None` when the token is
/// not one [`encode_page_token`] produced FOR THAT LISTING — which covers a value that is
/// not base64, one that decodes to no text, one carrying no envelope of this service's, one
/// whose envelope does not account for the key it carries, and one another paged read of
/// this service issued.
pub fn decode_page_token(listing: &str, token: &str) -> Option<String> {
    let bytes = ::aws_smithy_types::base64::decode(token).ok()?;
    let decoded = String::from_utf8(bytes).ok()?;
    let envelope = decoded.strip_prefix(PAGE_TOKEN_TAG)?;
    let (check, resume_at) = envelope.split_once(PAGE_TOKEN_SEPARATOR)?;
    (check == format!("{:016x}", page_token_check(listing, resume_at)))
        .then(|| resume_at.to_string())
}

/// The separator inside the page token of a read that reports COUNTS per group, which
/// orders its groups by the count before the group's name. Neither a resource type
/// (alphanumeric segments joined by `::`), an account id (twelve digits) nor a Region
/// name can carry this byte, so the split is unambiguous.
const GROUPED_COUNT_TOKEN_SEPARATOR: char = '|';

/// Encode the place a page of per-group counts resumes at — the count and the group
/// name of the first group it should report — as an opaque `NextToken`, with the codec
/// [`encode_page_token`] carries, for the `listing` that issues it.
///
/// The whole sort key is in the token rather than an offset, so a page resumes at the
/// same place even when resources are recorded or deleted between pages.
pub fn encode_grouped_count_token(listing: &str, count: i64, group_name: &str) -> String {
    encode_page_token(
        listing,
        &format!("{count}{GROUPED_COUNT_TOKEN_SEPARATOR}{group_name}"),
    )
}

/// The count and group name a `NextToken` the `listing` read issued resumes at, or `None`
/// when the token is not one [`encode_grouped_count_token`] produced for it: a count no
/// inventory can hold is not one of ours either.
pub fn decode_grouped_count_token(listing: &str, token: &str) -> Option<(i64, String)> {
    let decoded = decode_page_token(listing, token)?;
    let (count, group_name) = decoded.split_once(GROUPED_COUNT_TOKEN_SEPARATOR)?;
    if group_name.is_empty() {
        return None;
    }
    let count: i64 = count.parse().ok()?;
    (count >= 0).then_some((count, group_name.to_string()))
}

/// Encode the [`ResourceEvaluationPageKey`] a `ListResourceEvaluations` page should
/// resume at as an opaque `NextToken`.
pub fn encode_resource_evaluation_token(
    listing: &str,
    resume_at: &ResourceEvaluationPageKey,
) -> String {
    encode_page_token(listing, &format!("{}:{}", resume_at.0 .0, resume_at.1))
}

/// The [`ResourceEvaluationPageKey`] a `NextToken` resumes at, or `None` when the
/// token is malformed — i.e. not something [`encode_resource_evaluation_token`]
/// produced.
pub fn decode_resource_evaluation_token(
    listing: &str,
    token: &str,
) -> Option<ResourceEvaluationPageKey> {
    let decoded = decode_page_token(listing, token)?;
    let (nanos, id) = decoded.split_once(':')?;
    let nanos: i128 = nanos.parse().ok()?;
    if id.is_empty() {
        return None;
    }
    Some((::std::cmp::Reverse(nanos), id.to_string()))
}

/// The separator between the two fields of the key a pending aggregation request page
/// resumes at. An `AccountId` is twelve digits (`PendingAggregationRequest$
/// RequesterAccountId`, pattern `^\d{12}$`), so it never contains this character and
/// the key splits unambiguously.
const PENDING_AGGREGATION_REQUEST_KEY_SEPARATOR: char = '#';

/// Encode the (account, Region) key a `DescribePendingAggregationRequests` page should
/// resume at as an opaque `NextToken`.
pub fn encode_pending_aggregation_request_token(listing: &str, key: &(String, String)) -> String {
    encode_page_token(
        listing,
        &format!(
            "{}{PENDING_AGGREGATION_REQUEST_KEY_SEPARATOR}{}",
            key.0, key.1
        ),
    )
}

/// The (account, Region) key a `NextToken` resumes at, or `None` when the token is
/// malformed — i.e. not something [`encode_pending_aggregation_request_token`]
/// produced, so it does not decode to an account id of twelve digits and a non-empty
/// Region.
pub fn decode_pending_aggregation_request_token(
    listing: &str,
    token: &str,
) -> Option<(String, String)> {
    let key = decode_page_token(listing, token)?;
    let (account, region) = key.split_once(PENDING_AGGREGATION_REQUEST_KEY_SEPARATOR)?;
    let well_formed = is_account_id(account) && !region.is_empty();
    well_formed.then(|| (account.to_string(), region.to_string()))
}

/// Encode `fields` as one opaque page token.
///
/// Every field is LENGTH-PREFIXED rather than joined on a separator: a `ResourceType`
/// (`StringWithCharLimit256`), a `ResourceId` (`BaseResourceId`) and a rule name are
/// unconstrained strings, so no character can be claimed as a separator without a value
/// that contains it splitting the key wrongly. The ONE place that encoding is written,
/// so the paged reads that resume at a multi-field key cannot drift apart.
fn encode_length_prefixed_token(listing: &str, fields: &[&str]) -> String {
    let mut encoded = String::new();
    for field in fields {
        encoded.push_str(&format!("{}:{field}", field.len()));
    }
    encode_page_token(listing, &encoded)
}

/// The `count` fields a length-prefixed token carries, or `None` when the token is
/// malformed — i.e. not something [`encode_length_prefixed_token`] produced for that
/// many fields, so its length-prefixed fields do not account for exactly its decoded
/// bytes.
fn decode_length_prefixed_token(listing: &str, token: &str, count: usize) -> Option<Vec<String>> {
    let decoded = decode_page_token(listing, token)?;
    let mut rest = decoded.as_str();
    let mut fields: Vec<String> = Vec::with_capacity(count);
    for _ in 0..count {
        let (length, tail) = rest.split_once(':')?;
        let length: usize = length.parse().ok()?;
        fields.push(tail.get(..length)?.to_string());
        rest = tail.get(length..)?;
    }
    rest.is_empty().then_some(fields)
}

/// Encode the [`EvaluationResultKey`] a `GetComplianceDetailsByConfigRule` page should
/// resume at as an opaque `NextToken`.
pub fn encode_evaluation_result_token(listing: &str, key: &EvaluationResultKey) -> String {
    encode_length_prefixed_token(listing, &[&key.0, &key.1, &key.2])
}

/// The [`EvaluationResultKey`] a `NextToken` resumes at, or `None` when the token is
/// malformed — i.e. not something [`encode_evaluation_result_token`] produced.
pub fn decode_evaluation_result_token(listing: &str, token: &str) -> Option<EvaluationResultKey> {
    let mut fields = decode_length_prefixed_token(listing, token, 3)?.into_iter();
    Some((fields.next()?, fields.next()?, fields.next()?))
}

/// What identifies one evaluation result within ONE RESOURCE's evaluation details: the
/// Config rule that recorded it and the mode that rule was evaluated in.
///
/// The resource is fixed by the request a `GetComplianceDetailsByResource` report
/// answers, so this pair is what the results of one resource differ along; ordering it
/// gives the report a stable total order a page can resume at.
pub type ResourceComplianceDetailKey = (String, String);

/// Encode the [`ResourceComplianceDetailKey`] a `GetComplianceDetailsByResource` page
/// should resume at as an opaque `NextToken`.
pub fn encode_resource_compliance_detail_token(
    listing: &str,
    key: &ResourceComplianceDetailKey,
) -> String {
    encode_length_prefixed_token(listing, &[&key.0, &key.1])
}

/// The [`ResourceComplianceDetailKey`] a `NextToken` resumes at, or `None` when the
/// token is malformed — i.e. not something
/// [`encode_resource_compliance_detail_token`] produced.
pub fn decode_resource_compliance_detail_token(
    listing: &str,
    token: &str,
) -> Option<ResourceComplianceDetailKey> {
    let mut fields = decode_length_prefixed_token(listing, token, 2)?.into_iter();
    Some((fields.next()?, fields.next()?))
}

/// What identifies one evaluation result within a CONFORMANCE PACK's compliance
/// details: the Config rule the pack deployed that recorded it, and that result's own
/// identity within the rule ([`EvaluationResultKey`]).
///
/// A pack's details span every rule it deployed, so the rule name is part of the key;
/// ordering the pair gives the report a stable total order a page can resume at.
pub type ConformancePackComplianceDetailKey = (String, EvaluationResultKey);

/// Encode the [`ConformancePackComplianceDetailKey`] a
/// `GetConformancePackComplianceDetails` page should resume at as an opaque `NextToken`.
pub fn encode_conformance_pack_compliance_detail_token(
    listing: &str,
    key: &ConformancePackComplianceDetailKey,
) -> String {
    let (rule_name, (resource_type, resource_id, evaluation_mode)) = key;
    encode_length_prefixed_token(
        listing,
        &[rule_name, resource_type, resource_id, evaluation_mode],
    )
}

/// The [`ConformancePackComplianceDetailKey`] a `NextToken` resumes at, or `None` when
/// the token is malformed — i.e. not something
/// [`encode_conformance_pack_compliance_detail_token`] produced.
pub fn decode_conformance_pack_compliance_detail_token(
    listing: &str,
    token: &str,
) -> Option<ConformancePackComplianceDetailKey> {
    let mut fields = decode_length_prefixed_token(listing, token, 4)?.into_iter();
    Some((
        fields.next()?,
        (fields.next()?, fields.next()?, fields.next()?),
    ))
}

/// What identifies one resource in a report ABOUT resources: the
/// `(resourceType, resourceId)` pair that identifies a resource in Config, which is
/// also the key [`resource_compliance`] reports a resource under and therefore the
/// ordering a `DescribeComplianceByResource` page resumes at.
pub type ComplianceByResourceKey = (String, String);

/// Encode the [`ComplianceByResourceKey`] a `DescribeComplianceByResource` page should
/// resume at as an opaque `NextToken`.
pub fn encode_compliance_by_resource_token(
    listing: &str,
    key: &ComplianceByResourceKey,
) -> String {
    encode_length_prefixed_token(listing, &[&key.0, &key.1])
}

/// The [`ComplianceByResourceKey`] a `NextToken` resumes at, or `None` when the token is
/// malformed — i.e. not something [`encode_compliance_by_resource_token`] produced.
pub fn decode_compliance_by_resource_token(
    listing: &str,
    token: &str,
) -> Option<ComplianceByResourceKey> {
    let mut fields = decode_length_prefixed_token(listing, token, 2)?.into_iter();
    Some((fields.next()?, fields.next()?))
}

/// Encode the resource key a `DescribeRemediationExecutionStatus` page should resume at
/// as an opaque `NextToken`.
pub fn encode_remediation_execution_token(listing: &str, resume_at: &(String, String)) -> String {
    encode_length_prefixed_token(listing, &[&resume_at.0, &resume_at.1])
}

/// The resource key a `NextToken` resumes at, or `None` when the token is malformed —
/// i.e. not something [`encode_remediation_execution_token`] produced.
pub fn decode_remediation_execution_token(
    listing: &str,
    token: &str,
) -> Option<(String, String)> {
    let mut fields = decode_length_prefixed_token(listing, token, 2)?.into_iter();
    Some((fields.next()?, fields.next()?))
}

/// Encode the resource key a `DescribeRemediationExceptions` page should resume at as an
/// opaque `NextToken`.
pub fn encode_remediation_exception_token(listing: &str, resume_at: &(String, String)) -> String {
    encode_length_prefixed_token(listing, &[&resume_at.0, &resume_at.1])
}

/// The resource key a `NextToken` resumes at, or `None` when the token is malformed —
/// i.e. not something [`encode_remediation_exception_token`] produced.
pub fn decode_remediation_exception_token(
    listing: &str,
    token: &str,
) -> Option<(String, String)> {
    let mut fields = decode_length_prefixed_token(listing, token, 2)?.into_iter();
    Some((fields.next()?, fields.next()?))
}
