// SPDX-License-Identifier: CC0-1.0

//! How a paginated read of this service pages over the list it answers from.
//!
//! One SELECTION, one position in it: a `NextToken` this service issues carries the position
//! the next page starts at, ENCIPHERED under the secret its own store holds and bound to the
//! selection the page was computed under ([`PageCursor`]) — so nothing of the position is
//! readable in the token, no caller can assemble one, and a token issued for another
//! selection resumes nothing. A token this service did not issue for the read presenting it
//! is refused instead, in the wording that read states it. How large a page is comes from
//! that request's own `MaxRecords`, bounded by what the model documents for the member and by
//! the cap the read holds its pages to ([`page_limit`],
//! [`max_records_out_of_range_within`]), so no read answers more than it says it does.

use super::*;

use ::service_common::page_tokens::POSITION_BLOCK_BYTES;

use crate::ops::types::Filter;

/// The secret ONE store's continuation tokens are carried under: the workspace's own reading
/// of a page-token key, re-exported here so this service's state holds one of those rather
/// than a secret of its own invention.
pub use ::service_common::page_tokens::PageTokenKey;

/// The message a paginated read refuses an unusable `NextToken` with in the PAST tense,
/// the form `DescribeAutoScalingGroups` and `DescribeScalingActivities` serve.
///
/// The refusal quotes the token the caller sent — that is the only thing the caller can
/// act on, since the token it is holding is not one this service will resume from. The
/// quoted token is the only variable part; the rest is fixed text, as the recorded
/// refusals of the reads that serve this sentence state it.
pub fn invalid_next_token_message(token: &str) -> String {
    format!("The token '{token}' was invalid")
}

/// The same sentence in the PRESENT tense, the form `DescribeNotificationConfigurations`,
/// `DescribeScheduledActions`, `DescribeAutoScalingInstances`, `DescribeWarmPool`,
/// `DescribeLoadBalancers` and `DescribeTrafficSources` serve: the sentence is about the
/// token the caller is holding now.
///
/// Separate from [`invalid_next_token_message`] because the sentence is each read's own —
/// the reads that answer the past-tense form state it as recorded for them, and
/// `DescribePolicies` names the member by its role ([`invalid_pagination_token_message`]) —
/// so one read's wording is not the others' to change.
pub fn invalid_next_token_message_in_present_tense(token: &str) -> String {
    format!("The token '{token}' is invalid")
}

/// The message `DescribeInstanceRefreshes` refuses an unusable `NextToken` with: the
/// present-tense sentence about the token the caller is holding, TERMINATED by a period,
/// as that read's own recorded refusal states it.
///
/// Separate from the two above because how the sentence ends is each read's own: this one
/// closes it, the reads above leave it open, and `DescribePolicies` names the member by its
/// role instead ([`invalid_pagination_token_message`]). The token the request sent, quoted,
/// is the only variable part.
pub fn invalid_next_token_message_terminated(token: &str) -> String {
    format!("{}.", invalid_next_token_message_in_present_tense(token))
}

/// The refusal the two reads that treat an unusable `NextToken` as a bad member VALUE
/// answer: the member as the model names it, and the value the request submitted for it.
///
/// `DescribeTags` and `DescribeLoadBalancerTargetGroups` answer the service-common
/// `ValidationError` for a LEGAL token they did not issue rather than the modelled
/// `InvalidNextToken` their sibling reads answer, as each one's own recorded refusal of such a
/// token states it, so this is the whole message and the token is its only variable part. It
/// is not the refusal of a token the member's own character class does not admit: that is a
/// fault in the request's text, stated by the validation layer in this service's constraint
/// envelope, whichever read was called.
pub fn next_token_value_violation_message(token: &str) -> String {
    format!("NextToken: {token}")
}

/// The refusal `DescribeLoadBalancers` and `DescribeTrafficSources` answer a request that
/// carries a `NextToken` WITHOUT a `MaxRecords` with.
///
/// `DescribeLoadBalancers` and `DescribeTrafficSources` page a group's attachments against the
/// page size the request states, and their recorded refusal of a token sent with no page size
/// is this sentence: a resumption token names a position inside a page sequence, so the size
/// that sequence was produced under has to be stated beside it. Wholly fixed text — it names
/// the two members the rule is about and nothing the request carried — and it is answered
/// BEFORE the token itself is read, because a token without the page size is unusable whatever
/// it says. `DescribeLoadBalancerTargetGroups` states no such pair, so a token sent to it
/// with no page size is read for the token it is and answered for its own value
/// ([`next_token_value_violation_message`]) — the precedence is each read's.
pub fn next_token_without_max_records_message() -> String {
    "Cannot specify NextToken without MaxRecords".to_string()
}

/// The message `DescribePolicies` refuses an unusable `NextToken` with: the sentence that
/// operation's own recorded refusal states, which names the member by its role (a
/// pagination token) and quotes the token the caller sent.
///
/// Separate from [`invalid_next_token_message`] because the sentence is this
/// operation's: the one above is the example wording its callers already answer with,
/// and rewording them is not this operation's to do.
pub fn invalid_pagination_token_message(token: &str) -> String {
    format!("The pagination token '{token}' is invalid")
}

/// WHAT a paginated read is paging over: the read's own name followed by the criteria that
/// decide which items its list holds, as the request stated them.
///
/// A continuation token names a position in ONE list, so the token a read hands back has to
/// carry which list that was: resumed against another selection the same ordinal is a
/// different item, and a walk that changed its criteria mid-way would silently skip or repeat
/// items instead of being told the token does not belong to it. The criteria are the
/// EFFECTIVE ones — the values the read selects by after its own defaults are applied — so a
/// request that spells one of them out and one that leaves it to the default are one
/// selection, and a conjunction of criteria is order-independent, so a list of values is
/// rendered as the set it selects by ([`Self::values`], [`Self::filters`]).
///
/// The page SIZE is not a criterion: it decides how many of the selected items one call
/// answers with, not which items the list holds, so a read resumes a token of its own
/// selection whatever page size the next call asks for.
#[derive(Debug, Clone)]
pub struct PageSelection(String);

impl PageSelection {
    /// The selection of `read`, before any criterion is stated: the read's own name, so a
    /// token one paginated read of this service issued never names a position in another's
    /// list.
    pub fn of(read: &str) -> Self {
        Self(read.to_string())
    }

    /// A criterion the request states as ONE value, absent where the request carries none —
    /// "every group of the account" and "the group of this name" are two selections, not one.
    pub fn value(self, member: &str, value: Option<&str>) -> Self {
        self.criterion(
            member,
            value.map_or_else(|| ABSENT_CRITERION.to_string(), rendered_value),
        )
    }

    /// A criterion the request states as a LIST of values, which selects by the SET of them:
    /// the same values in another order select the same items, so the rendering is sorted and
    /// deduplicated.
    pub fn values<'a>(self, member: &str, values: impl IntoIterator<Item = &'a str>) -> Self {
        let mut rendered: Vec<String> = values.into_iter().map(rendered_value).collect();
        rendered.sort();
        rendered.dedup();
        self.criterion(member, rendered.join(CRITERION_VALUE_SEPARATOR))
    }

    /// A criterion that is on or off, as the read resolved it from the request and its own
    /// documented default.
    pub fn flag(self, member: &str, value: bool) -> Self {
        self.criterion(member, value.to_string())
    }

    /// A criterion the request states as an INSTANT, absent where it carries none: rendered
    /// to the nanosecond, so two bounds a nanosecond apart are two selections.
    pub fn instant(self, member: &str, value: Option<::aws_smithy_types::DateTime>) -> Self {
        self.criterion(
            member,
            value.map_or_else(
                || ABSENT_CRITERION.to_string(),
                |instant| format!("{}.{:09}", instant.secs(), instant.subsec_nanos()),
            ),
        )
    }

    /// The `Filters` a request limits its results by: each filter is its own name and the set
    /// of values it admits, and the filters are ANDed, so the filters themselves are a set
    /// too.
    pub fn filters(self, member: &str, filters: &[Filter]) -> Self {
        let mut rendered: Vec<String> = filters
            .iter()
            .map(|filter| {
                let mut values: Vec<String> = filter
                    .values
                    .iter()
                    .flatten()
                    .map(|value| rendered_value(value.as_str()))
                    .collect();
                values.sort();
                values.dedup();
                format!(
                    "{}{CRITERION_VALUE_SEPARATOR}{}",
                    filter
                        .name
                        .as_deref()
                        .map_or_else(|| ABSENT_CRITERION.to_string(), rendered_value),
                    values.join(CRITERION_VALUE_SEPARATOR)
                )
            })
            .collect();
        rendered.sort();
        rendered.dedup();
        self.criterion(member, rendered.join(CRITERION_SEPARATOR))
    }

    /// This selection as the text a cursor is bound to.
    pub fn text(&self) -> &str {
        &self.0
    }

    /// Append one criterion, under the member the request carried it on.
    fn criterion(mut self, member: &str, rendered: String) -> Self {
        self.0.push_str(CRITERION_SEPARATOR);
        self.0.push_str(member);
        self.0.push_str(CRITERION_VALUE_SEPARATOR);
        self.0.push_str(&rendered);
        self
    }
}

/// One value of a criterion, written under its own length: a selection is built from request
/// text, so "a" and "b" beside each other must not render as the one value "ab" whatever
/// separator a request happens to carry inside a name.
fn rendered_value(value: &str) -> String {
    format!("{}:{value}", value.len())
}

/// What a criterion the request does not carry renders as, which no value of the length-prefixed
/// form above can collide with.
const ABSENT_CRITERION: &str = "-";

/// How one criterion of a selection is separated from the next.
const CRITERION_SEPARATOR: &str = "\u{1e}";

/// How a criterion is separated from its values, and one value from the next.
const CRITERION_VALUE_SEPARATOR: &str = "\u{1f}";

/// The cursor ONE paginated read pages its list with: the store's own secret, the selection
/// the page is computed under, and how many items one page holds.
///
/// Built once per call, so the token a page hands back and the token the NEXT call presents
/// are read against one selection and cannot drift apart: a read mints with
/// [`Self::page`] or [`Self::token_for`] and resolves with [`Self::offset_of`].
#[derive(Debug)]
pub struct PageCursor {
    /// The secret this store carries its cursors under ([`PageTokenKey`]).
    key: PageTokenKey,
    /// A fixed-width stand-in for the selection the page belongs to, so the token a read
    /// issues is the same size whatever the request spent stating its criteria
    /// ([`SELECTION_TAG_BYTES`]).
    selection: [u8; SELECTION_TAG_BYTES],
    /// How many items one page of this read holds ([`page_limit`]).
    limit: usize,
}

impl PageCursor {
    /// The cursor of a read of `selection`, paging with the request's `max_records`, carried
    /// under the secret `key` its store holds.
    pub fn new(key: PageTokenKey, selection: &PageSelection, max_records: Option<i32>) -> Self {
        Self {
            key,
            selection: selection_tag(selection),
            limit: page_limit(max_records),
        }
    }

    /// How many items one page of this read holds.
    ///
    /// For a read that walks its list lazily rather than handing a slice to [`Self::page`]:
    /// one page size, whichever way the page is cut.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// The `NextToken` this read hands back to resume at `offset`.
    ///
    /// "The token for the next set of items to return. (You received this token from a
    /// previous call.)" (`DescribeScalingActivitiesType$NextToken`) is the whole of what a
    /// caller is told about a token: it is a CURSOR this service resolves back into a
    /// position ([`Self::offset_of`]) and nothing a caller reads, counts or constructs. So
    /// the position travels ENCIPHERED under this store's secret, beside the selection it is
    /// a position in: a caller reads no position out of the token it is holding, cannot
    /// produce the token for a position this read never offered, and cannot carry a token
    /// over to a read of another selection.
    ///
    /// The enciphered block is rendered in the 8-4-4-4-12 hexadecimal form THIS service
    /// renders every opaque value it mints for a client to hand back in — the id of a scaling
    /// activity, the id of an instance refresh, the resource segment of an ARN (the state's
    /// own `uuid_shaped`) — so a continuation token of EVERY paginated read of
    /// the service is one value of that one form, 32 hexadecimal digits in five groups,
    /// whatever the selection it belongs to. The form is this service's own and is recorded
    /// behaviour rather than a modelled rule: the model says nothing of how a token is
    /// written beyond the character class `XmlString` admits, and what the recorded answers
    /// of its paginated reads carry is a value of that identifier form.
    pub fn token_for(&self, offset: usize) -> String {
        ::uuid::Uuid::from_bytes(self.key.encipher(self.position_block(offset))).to_string()
    }

    /// The position a `NextToken` resumes at, or `None` for every value THIS read did not
    /// issue: one that is not of the issued form at all, one that carries another selection,
    /// and one that is not the exact string handed out for the position it carries.
    ///
    /// A token carries no authenticator beside its position — the form is one block wide —
    /// so what tells a token this read issued from a value a caller assembled is the
    /// SELECTION the deciphered block carries: a block this key did not encipher carries this
    /// read's selection only by chance (one value in 2^64). The identity check then re-mints
    /// the position read out of the block and requires the result to equal the token
    /// presented, character for character, which refuses every other spelling of the same
    /// block (upper case, the unhyphenated form, a braced one). The position 0 is refused
    /// with them: the first page is reached with no token at all, so no token for it is ever
    /// issued.
    pub fn offset_of(&self, token: &str) -> Option<usize> {
        let block = self
            .key
            .decipher(::uuid::Uuid::try_parse(token).ok()?.into_bytes());
        let (selection, offset) = block.split_at(SELECTION_TAG_BYTES);
        if selection != self.selection {
            return None;
        }
        let offset = usize::try_from(u64::from_be_bytes(offset.try_into().ok()?)).ok()?;
        (offset > 0 && self.token_for(offset) == token).then_some(offset)
    }

    /// One page of `items` from `offset`, plus the `NextToken` that follows it.
    ///
    /// A token follows the page only when items remain BEYOND it: "this value is null when
    /// there are no more items to return" (`ActivitiesType$NextToken`), so a page that holds
    /// everything the read selected advertises no continuation.
    pub fn page<T: Clone>(&self, items: &[T], offset: usize) -> (Vec<T>, Option<String>) {
        let start = offset.min(items.len());
        let end = start.saturating_add(self.limit).min(items.len());
        let next = (end < items.len()).then(|| self.token_for(end));
        (items[start..end].to_vec(), next)
    }

    /// What one token carries: the selection the position belongs to, then the position, in
    /// the one block the issued form is wide.
    fn position_block(&self, offset: usize) -> [u8; POSITION_BLOCK_BYTES] {
        let mut block = [0_u8; POSITION_BLOCK_BYTES];
        let (selection, position) = block.split_at_mut(SELECTION_TAG_BYTES);
        selection.copy_from_slice(&self.selection);
        position.copy_from_slice(&(offset as u64).to_be_bytes());
        block
    }
}

/// How many bytes of the block a token carries name the SELECTION the position belongs to:
/// half of it, with the position in the other half.
///
/// The selection is what tells a token this service issued for one list from a value a caller
/// assembled or carried over from another list, since the form leaves no room for an
/// authenticator beside the position ([`PageCursor::offset_of`]), and the position is the
/// ordinal of an item, which this many bytes holds for any list a read could page.
const SELECTION_TAG_BYTES: usize = POSITION_BLOCK_BYTES / 2;

/// The stand-in `selection` travels inside a token as: the leading bytes of the digest the
/// workspace identifies a paging scope by
/// ([`::service_common::page_tokens::scope_digest_bytes`]), which is built from request text
/// of no bounded length and is therefore digested rather than carried.
///
/// Taking the LEADING bytes of that digest keeps the property the digest has — two different
/// selections agree only by accident, now at one chance in 2^64 rather than one in 2^256 —
/// while fitting the half of the block the position does not use.
fn selection_tag(selection: &PageSelection) -> [u8; SELECTION_TAG_BYTES] {
    let digest = ::service_common::page_tokens::scope_digest_bytes(selection.text());
    let mut tag = [0_u8; SELECTION_TAG_BYTES];
    tag.copy_from_slice(&digest[..SELECTION_TAG_BYTES]);
    tag
}

/// How many items one page holds, from the request's `MaxRecords`: absent or
/// non-positive it falls back to [`DEFAULT_MAX_RECORDS`], and it is capped at
/// [`MAX_MAX_RECORDS`].
///
/// Separate from [`page`] because a describe that pages over its own cursor
/// rather than over an offset still bounds its page the same way.
pub fn page_limit(max_records: Option<i32>) -> usize {
    max_records
        .filter(|value| *value > 0)
        .map_or(DEFAULT_MAX_RECORDS, |value| {
            (value as usize).min(MAX_MAX_RECORDS)
        })
}

/// A request's `MaxRecords` when it is outside the range the model documents
/// ("The default value is 50 and the maximum value is 100"), for an operation to
/// refuse: `None` when the request omits it or carries an acceptable value.
pub fn max_records_out_of_range(max_records: Option<i32>) -> Option<i32> {
    max_records_out_of_range_within(
        max_records,
        i32::try_from(MAX_MAX_RECORDS).unwrap_or(i32::MAX),
    )
}

/// The same test for a read whose own ceiling is not [`MAX_MAX_RECORDS`] — the
/// name-ordered describes honour 100 and `DescribeWarmPool` honours 50 — so the bound
/// checked and the bound stated ([`max_records_violation_message_within`]) cannot drift
/// apart.
pub fn max_records_out_of_range_within(max_records: Option<i32>, ceiling: i32) -> Option<i32> {
    max_records.filter(|value| *value < MIN_MAX_RECORDS || *value > ceiling)
}

/// The message a paginated read refuses a `MaxRecords` outside that range with: the
/// sentence that belongs to the bound the value missed
/// ([`max_records_violation_message_within`]).
pub fn max_records_violation_message(max_records: i32) -> String {
    max_records_violation_message_within(
        max_records,
        i32::try_from(MAX_MAX_RECORDS).unwrap_or(i32::MAX),
    )
}

/// The same sentence for a read whose own ceiling is not [`MAX_MAX_RECORDS`]: the
/// name-ordered describes honour 100 and `DescribeWarmPool` honours 50, so the ceiling
/// the value missed is the caller's to name.
///
/// THE ONE COPY of that sentence for every paginated read of this service, whichever
/// ceiling it holds its pages to — and a value is weighed against TWO bounds, under the
/// sentence each of them carries:
///
/// * the member's own bounds, which every paginated read of the service shares
///   ([`MIN_MAX_RECORDS`] to [`MAX_MAX_RECORDS`]): a value outside them is a member value
///   outside its bounds and is stated as one ([`constraint_violation_message`]), naming the
///   bound of the MEMBER rather than the read's own cap;
/// * the page cap of THIS read, where it is smaller than the member's ceiling: a value
///   inside the member's bounds but past that cap asks for more records than the read
///   returns, which is the service's own limit ([`over_page_cap_message`]).
pub fn max_records_violation_message_within(max_records: i32, ceiling: i32) -> String {
    let member_ceiling = i32::try_from(MAX_MAX_RECORDS).unwrap_or(i32::MAX);
    if max_records < MIN_MAX_RECORDS {
        return constraint_violation_message(
            max_records,
            "maxRecords",
            &format!("Member must have value greater than or equal to {MIN_MAX_RECORDS}"),
        );
    }
    if max_records > member_ceiling {
        return constraint_violation_message(
            max_records,
            "maxRecords",
            &format!("Member must have value less than or equal to {member_ceiling}"),
        );
    }
    over_page_cap_message(ceiling)
}

/// The sentence a paginated read refuses a `MaxRecords` inside the member's own bounds but
/// ABOVE the page cap it holds its pages to with, which names that cap.
///
/// `MaxRecords` is a plain integer in this service's model, with no range of its own
/// (`smithy_query(query="shape",shape="MaxRecords")`), so a cap smaller than the member's
/// ceiling is not a constraint the request failed to satisfy: it is how many records the
/// read is willing to return, and the refusal says so. The cap is the operation's own — the
/// name-ordered describes hold their pages to [`MAX_MAX_RECORDS`] and the instance and
/// warm-pool reads to [`DEFAULT_MAX_RECORDS`] — so it is the only variable part of the
/// sentence; the rest is fixed text.
pub fn over_page_cap_message(ceiling: i32) -> String {
    format!("The number of records returned is limited to {ceiling}")
}

/// The most names a describe may filter by, which the model documents on
/// `AutoScalingGroupNames`: "By default, you can only specify up to 50 names. You
/// can optionally increase this limit using the MaxRecords property."
pub fn max_filter_names(max_records: Option<i32>) -> usize {
    max_records
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(DEFAULT_MAX_RECORDS)
        .max(DEFAULT_MAX_RECORDS)
}

/// `MaxRecords` when the request omits it.
///
/// From the model's own documentation for `AutoScalingGroupNamesType$MaxRecords`:
/// "The default value is 50 and the maximum value is 100."
pub const DEFAULT_MAX_RECORDS: usize = 50;

/// The largest `MaxRecords` the service honours (same documentation).
pub const MAX_MAX_RECORDS: usize = 100;

/// The smallest `MaxRecords` a request may ask for: a page holds items, so it holds at
/// least one.
pub const MIN_MAX_RECORDS: i32 = 1;

/// `MaxRecords` when a read of the scaling activities omits it.
///
/// From the model's own documentation for `DescribeScalingActivitiesType$MaxRecords`:
/// "The default value is 100 and the maximum value is 100" — a larger default than the
/// name-ordered describes take, so that operation names it where it pages.
pub const DEFAULT_ACTIVITY_MAX_RECORDS: i32 = 100;

/// `MaxRecords` when a read of a group's load-balancer attachments omits it.
///
/// From the model's own documentation for
/// `DescribeLoadBalancerTargetGroupsRequest$MaxRecords`: "The default value is 100 and the
/// maximum value is 100" — the same larger default the scaling activities take, stated
/// separately because it is that operation's documentation that says so.
pub const DEFAULT_ATTACHMENT_MAX_RECORDS: i32 = 100;
