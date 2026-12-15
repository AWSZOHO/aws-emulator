// SPDX-License-Identifier: CC0-1.0

//! The ONE paging rule every paginated list operation of this service reads a page
//! through.
//!
//! `ListProfiles`, `ListProfileAssociations` and `ListProfileResourceAssociations`
//! page identically — decode the `NextToken` the call carried, resume strictly after
//! the record the page that issued it ended on, cut at most `MaxResults` records, and
//! report a token only while something is actually left — and differ in three things
//! only: the marker their tokens carry, the stored records they walk, and the error
//! enum each names its `InvalidNextTokenException` under. [`PageCursor`] is that rule;
//! a handler supplies those three differences and nothing else.

/// The largest page a list operation of this service returns: `MaxResults`'
/// modelled maximum (`range 1..100`) on both `ListProfiles` and
/// `ListProfileAssociations`.
const MAX_PAGE_SIZE: usize = 100;

/// The page size a list call that named no `MaxResults` uses, clamped into the
/// modelled range.
fn page_size(max_results: Option<i32>) -> usize {
    max_results
        .and_then(|requested| usize::try_from(requested).ok())
        .unwrap_or(MAX_PAGE_SIZE)
        .clamp(1, MAX_PAGE_SIZE)
}

/// An opaque continuation token resuming strictly after `last_returned_id`.
///
/// `marker` names the issuing operation and token version, so a token one list
/// operation issued is not read as a resume point by another — without it any
/// hex-decodable string would be accepted as a continuation. Hex keeps the token
/// printable whatever an id contains while staying decodable by the next call.
fn encode_next_token(marker: &str, last_returned_id: &str) -> String {
    ::hex::encode(format!("{marker}{last_returned_id}"))
}

/// The id a token issued by [`encode_next_token`] under `marker` resumes after,
/// or `None` for any value that operation never issued.
fn decode_next_token(marker: &str, token: &str) -> Option<String> {
    let decoded = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    let resume_after = decoded.strip_prefix(marker)?;
    (!resume_after.is_empty()).then(|| resume_after.to_string())
}

/// `InvalidNextTokenException` for a `NextToken` this service never issued.
fn invalid_next_token(token: &str) -> crate::ops::types::InvalidNextTokenException {
    crate::ops::types::InvalidNextTokenException {
        message: Some(format!(
            "The NextToken value {token} is not a pagination token this operation issued."
        )),
    }
}

/// Where one page of a list operation starts, how many records it holds, and what a
/// token it issues is made of.
///
/// Built by [`Self::resume`] from the request's `NextToken` and `MaxResults`, read by
/// [`Self::range`] to bound the stored records the page comes out of, and spent by
/// [`Self::cut`], which answers the page together with the `NextToken` to report.
#[derive(Debug)]
pub struct PageCursor {
    /// The marker every token the issuing operation mints carries, so a token it did
    /// not issue is recognisable rather than being read as some other resume point.
    marker: &'static str,
    /// The stored id the page starts strictly after; `None` for a call that carried
    /// no token, which starts at the beginning.
    resume_after: Option<String>,
    /// The most records this page holds.
    page_size: usize,
}

impl PageCursor {
    /// The cursor a list call reads its page through: `next_token` as that
    /// operation's own continuation, `max_results` as the page size.
    ///
    /// No token starts at the beginning; a token resumes strictly after the last
    /// record the page that issued it returned; a value the operation never issued is
    /// refused. `MaxResults` is modelled `range 1..100` on every list operation of
    /// this service, so the boundary validator has already refused anything outside
    /// it; an absent one pages at that maximum.
    ///
    /// The refusal is returned as the error BODY rather than a ready-made error,
    /// which the calling operation lifts into its own error enum at the call site
    /// (`.map_err(ThatOperationErrorModeled::InvalidNextTokenException)`): every list
    /// operation models that one error under its own enum, and that enum is the only
    /// thing about the refusal that differs between them.
    pub fn resume(
        marker: &'static str,
        next_token: Option<&str>,
        max_results: Option<i32>,
    ) -> Result<Self, crate::ops::types::InvalidNextTokenException> {
        let resume_after = match next_token {
            None => None,
            Some(token) => {
                Some(decode_next_token(marker, token).ok_or_else(|| invalid_next_token(token))?)
            }
        };
        Ok(Self {
            marker,
            resume_after,
            page_size: page_size(max_results),
        })
    }

    /// The key range this page is read out of, for the `BTreeMap` the operation keeps
    /// its records in: from the resume point, exclusive of the record the previous
    /// page ended on, to the end of the store.
    ///
    /// A range query, not a scan: resuming costs O(log n) + O(page) rather than
    /// walking every stored record on each page.
    pub fn range(&self) -> (::std::ops::Bound<&str>, ::std::ops::Bound<&str>) {
        let start = match self.resume_after.as_deref() {
            Some(after) => ::std::ops::Bound::Excluded(after),
            None => ::std::ops::Bound::Unbounded,
        };
        (start, ::std::ops::Bound::Unbounded)
    }

    /// Cut this page out of `remaining` — the records of [`Self::range`] that the
    /// operation's own filters have narrowed it to, so a page is `MaxResults`
    /// MATCHING records rather than whatever matched inside an unfiltered page — and
    /// answer it beside the `NextToken` the operation reports.
    ///
    /// `id_of` reads off a record the stored id a token resumes after. A token is
    /// emitted only when something is actually left to return, so the last page of a
    /// listing carries none.
    pub fn cut<I>(
        &self,
        mut remaining: I,
        id_of: impl Fn(&I::Item) -> &str,
    ) -> (Vec<I::Item>, Option<String>)
    where
        I: Iterator,
    {
        let page: Vec<I::Item> = remaining.by_ref().take(self.page_size).collect();
        let next_token = match page.last() {
            Some(last) if remaining.next().is_some() => {
                Some(encode_next_token(self.marker, id_of(last)))
            }
            _ => None,
        };
        (page, next_token)
    }
}
