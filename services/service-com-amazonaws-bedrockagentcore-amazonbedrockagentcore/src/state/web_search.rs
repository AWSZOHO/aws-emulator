// SPDX-License-Identifier: CC0-1.0

//! The WEB SEARCH tool of this data plane: which tool a request addresses, the pages the
//! index this emulator holds carries, and which of them a query selects, how they are
//! ranked, and what each one is reported with.
//!
//! `InvokeWebSearch` "searches the web and returns a ranked list of results[;] each result
//! includes a text extract from the page" and "you can filter the results by domain and by
//! publication date" (source: `smithy_query(query="doc", shape="InvokeWebSearch")`). So one
//! invocation answers three questions, and every one of them is answered here out of what
//! this service HOLDS:
//!
//! 1. **how well each page answers the query** — the share of the query's distinct terms a
//!    page carries, through the tree's ONE free-text search over a stored document
//!    ([`::service_common::document_text_search`]), the same reading the memory plane's
//!    relevance search makes of a stored record;
//! 2. **which of those the request admits** — the `filters` narrow the selection by domain
//!    and by publication time before anything is ranked;
//! 3. **in which order, and with what extract** — the share of the query's terms a page
//!    carries ranks it, and the `text` a result carries is a WINDOW of that page's own text
//!    around the first match, which is what "a text extract from the page" is. How far down
//!    that ranking the answer reaches is `maxResults` and not a relevance floor
//!    ([`WebIndex::search`]).
//!
//! # Where the pages come from
//!
//! This emulator opens no outbound connection, so nothing here fetches a page: the index is
//! the service's own, seeded once per engine ([`WebIndex::default`]) and read by every
//! invocation, exactly as the geocoding emulator answers a query for a place out of the
//! catalog it holds rather than out of AWS's global place data. A result therefore carries a
//! page the index really holds, with that page's own title, address, publication time and
//! text — never a page composed for the query that was asked.
//!
//! Every address in the index is under a name reserved for documentation and examples (RFC
//! 2606's `example.com`, `example.net` and `example.org`, and subdomains of them), so no
//! result attributes text to a site that exists and nothing a client follows leaves the
//! emulated environment.
//!
//! What the index has to COVER follows from what one invocation is asked:
//!
//! * pages across SEVERAL root domains, and a page on a subdomain of one of them, because
//!   `domainFilter` selects by root domain and "a root domain also matches its subdomains";
//! * pages published across a span of YEARS, because `publishedDateFilter` selects a
//!   publication window over them;
//! * a page whose publication time the index does not hold, because `publishedAt` "is absent
//!   when the publication time is not known" — such a page cannot be shown to fall inside a
//!   window, so a request that states one does not report it;
//! * more pages carrying a common term than a request's `maxResults` admits, so the cap
//!   selects among them rather than reporting everything that matched;
//! * pages carrying DIFFERENT shares of one query's terms, so the ranking has something to
//!   order.
//!
//! # What one invocation is allowed to cost
//!
//! Every factor of the work is bounded IN THIS CRATE, before any work proportional to it
//! runs, and none of the bounds is inherited from the request boundary:
//!
//! * the INDEX side is this service's own: [`INDEXED_PAGES`] pages of its own text, which no
//!   caller can grow;
//! * the QUERY side is bounded by [`MAX_WEB_SEARCH_QUERY_CHARS`] characters and the
//!   [`MAX_WEB_SEARCH_QUERY_TERMS`] distinct terms that length implies
//!   ([`refused_search_query`], which a handler asks BEFORE it reads the index), so the scan
//!   is at most that many terms over the index's own text;
//! * the DOMAIN side is bounded by [`MAX_DOMAIN_FILTER_DOMAINS`] entries per list
//!   ([`refused_domain_filter`]), and the walk itself reads no more than that many however
//!   long a list reaches it;
//! * the ANSWER is at most [`MAX_WEB_SEARCH_RESULTS`] results of one page's extract each.
//!
//! The first three are the bounds the model states on those members as well
//! (`smithy_query(query="shape", shape="InvokeWebSearchInput,DomainFilter")`), restated here
//! for the reason the memory plane restates its own search bounds
//! ([`super::memory_record_relevance`]): what this module may spend has to be decided here,
//! not by whether the validating walk happens to enforce a member-level trait.
//!
//! Nothing here writes: a search REPORTS what the index holds, so two identical invocations
//! answer alike and a later caller sees exactly what an earlier one saw. The search also runs
//! on the index the handler read OUT of the store ([`WebIndex::snapshot`]), so no caller's
//! query is scanned while this service's store is locked.

use ::service_common::document_text_search::{
    match_document, query_terms, DocumentFields, SearchableText, WindowBounds,
};

use crate::ops::types::{WebSearchFilters, WebSearchResult, WebSearchUserLocation};

/// The `webSearchId` of the web search tool Amazon Web Services manages, which is the one
/// tool this service holds: "the Amazon Web Services-managed web search tool is
/// `web-search.v1`" (source: `smithy_query(query="doc", shape="InvokeWebSearchInput",
/// member="webSearchId")`). No operation of either AgentCore plane creates a web search
/// tool, so an identifier other than this one addresses nothing.
pub const WEB_SEARCH_TOOL_ID: &str = "web-search.v1";

/// How many results one invocation reports when the request names no `maxResults`: "the
/// maximum number of results to return[;] defaults to 25" (source:
/// `smithy_query(query="doc", shape="InvokeWebSearchInput", member="maxResults")`).
pub const DEFAULT_WEB_SEARCH_MAX_RESULTS: usize = 25;

/// The most results one invocation reports, whatever it asks for: the maximum of the
/// `@range(min: 1, max: 25)` the model declares on `maxResults` (source:
/// `smithy_query(query="shape", shape="InvokeWebSearchInput")`), which is also its default, so
/// one answer is bounded here and not by what a request asks.
pub const MAX_WEB_SEARCH_RESULTS: usize = 25;

/// The most characters of `searchQuery` one invocation reads: the maximum of the
/// `@length(min: 1, max: 200)` the model declares on that member (source:
/// `smithy_query(query="shape", shape="InvokeWebSearchInput")`), restated here so the work
/// this module does is bounded by this crate rather than by the validating walk.
pub const MAX_WEB_SEARCH_QUERY_CHARS: usize = 200;

/// The most DISTINCT terms one query names: a term is one character at least and two terms are
/// separated by one more, so a query of [`MAX_WEB_SEARCH_QUERY_CHARS`] characters cannot name more
/// than half that many — the term count, not the character count, is the factor the scan of
/// the index is made of.
pub const MAX_WEB_SEARCH_QUERY_TERMS: usize = MAX_WEB_SEARCH_QUERY_CHARS.div_ceil(2);

/// The most domains one `domainFilter` list names: the maximum of the `@length(min: 1, max:
/// 100)` the model declares on `DomainFilter$include` and `$exclude` (source:
/// `smithy_query(query="shape", shape="DomainFilter")`), restated here for the reason
/// [`MAX_WEB_SEARCH_QUERY_CHARS`] is.
pub const MAX_DOMAIN_FILTER_DOMAINS: usize = 100;

/// The member one list of domains is refused under, which is the modelled member path.
const DOMAIN_INCLUDE_MEMBER: &str = "filters.domainFilter.include";
/// See [`DOMAIN_INCLUDE_MEMBER`].
const DOMAIN_EXCLUDE_MEMBER: &str = "filters.domainFilter.exclude";
/// The member a query is refused under, which is the modelled member path.
const SEARCH_QUERY_MEMBER: &str = "searchQuery";

/// How many characters of a page's own text one result's extract carries, and how much of it
/// the extract opens ahead of the first match.
///
/// AWS publishes no length for the extract, so this is the store's own: wide enough that the
/// sentence a term was found in is readable around it, and the same for every result, so two
/// pages matched alike are reported alike.
const EXTRACT_CHARS: usize = 240;
/// See [`EXTRACT_CHARS`].
const EXTRACT_LEAD_CHARS: usize = 48;
/// The most matches of one query stated inside one extract, which bounds the scan of a page's
/// text per invocation.
const EXTRACT_MAX_SPANS: usize = 8;

/// The sentence this operation's `AccessDeniedException` carries, for every reason IAM
/// withheld the call: the fact that the request was not authorized, and nothing of the
/// principal, the action or the policy that refused it.
///
/// RECORDED: a refused invocation of this tool answers exactly this sentence, which is NOT
/// the sentence the identity plane's mints answer — those carry IAM's own full account of the
/// decision ([`super::authorize`]), as their own recordings show. One surface's wording is
/// therefore not the other's, and neither is spelled twice.
pub const WEB_SEARCH_NOT_AUTHORIZED: &str = "the request is not authorized";

/// The ARN of the web search tool a request addresses: the resource the operation's own
/// documentation names, `arn:${Partition}:bedrock-agentcore:${Region}:aws:tool/web-search.v1`
/// (source: `smithy_query(query="doc", shape="InvokeWebSearch")`), with the tool identifier
/// taken from the REQUEST and the region from the credential scope it was signed for.
///
/// The account segment is `aws` and not this emulator's account id
/// ([`::engine::EMULATOR_ACCOUNT_ID`]): the tool belongs to Amazon Web Services rather than to
/// the calling account, which is what that segment of the published ARN states, and an IAM
/// statement scoped to the tool names it in exactly that spelling. The partition is the one
/// every ARN this emulator emits carries.
pub fn web_search_tool_arn(region: &str, web_search_id: &str) -> String {
    format!("arn:aws:{}:{region}:aws:tool/{web_search_id}", super::ARN_SERVICE)
}

/// How this service states the `ResourceNotFoundException` a request naming a web search tool
/// this service does not hold earns — "the specified resource does not exist[;] this can
/// happen when using an invalid identifier" — naming the kind of resource and the identifier
/// the request carried, as every other not-found sentence of this plane does
/// ([`super::code_interpreter_session_not_found`]).
pub fn web_search_tool_not_found(web_search_id: &str) -> String {
    format!("Web search tool not found: {web_search_id}")
}

/// The refusal of a `searchQuery` whose size this operation does not read, or `None` for one
/// it does.
///
/// Asked BEFORE the index is read, so neither the tokenising nor the scan ever runs on a
/// query past these bounds and no request-sized factor reaches either
/// ([`MAX_WEB_SEARCH_QUERY_CHARS`], [`MAX_WEB_SEARCH_QUERY_TERMS`]). The sentence is the validating
/// walk's own for the same violation, so a value it lets through and this operation refuses is
/// worded exactly as the walk would have worded it.
pub fn refused_search_query(search_query: &str) -> Option<String> {
    let characters = search_query.chars().count();
    if characters > MAX_WEB_SEARCH_QUERY_CHARS {
        return Some(crate::service::validation::member_length_maximum_refusal(
            SEARCH_QUERY_MEMBER,
            MAX_WEB_SEARCH_QUERY_CHARS as i64,
        ));
    }
    // The character bound implies the term bound, so this cannot fire while that one holds;
    // it is stated because the TERMS are the factor the scan is made of, and a bound the code
    // does not apply is not a bound.
    (query_terms(search_query).len() > MAX_WEB_SEARCH_QUERY_TERMS).then(|| {
        crate::service::validation::member_length_maximum_refusal(
            SEARCH_QUERY_MEMBER,
            MAX_WEB_SEARCH_QUERY_CHARS as i64,
        )
    })
}

/// The refusal of a `domainFilter` naming more domains than one filter reads, or `None` for
/// one it reads.
///
/// Asked BEFORE the index is read, for the same reason [`refused_search_query`] is: the two
/// lists are caller-supplied and each is walked once per page, so the factor is bounded before
/// any walk happens.
pub fn refused_domain_filter(filters: Option<&WebSearchFilters>) -> Option<String> {
    let domains = filters.and_then(|filters| filters.domain_filter.as_ref())?;
    let too_many = |list: &Option<Vec<String>>| {
        list.as_ref()
            .is_some_and(|domains| domains.len() > MAX_DOMAIN_FILTER_DOMAINS)
    };
    let member = if too_many(&domains.include) {
        DOMAIN_INCLUDE_MEMBER
    } else if too_many(&domains.exclude) {
        DOMAIN_EXCLUDE_MEMBER
    } else {
        return None;
    };
    Some(crate::service::validation::member_length_maximum_refusal(
        member,
        MAX_DOMAIN_FILTER_DOMAINS as i64,
    ))
}

/// The refusal of a `userLocation` this operation does not read, or `None` for one it does.
///
/// "The value is checked against assigned ISO 3166-1 alpha-2 codes, so unassigned and
/// user-assigned codes such as `UK` and `XK`, empty or whitespace-only values are rejected[;]
/// an omitted value is treated as absent" (source: `smithy_query(query="doc",
/// shape="InvokeWebSearchInput", member="userLocation")`). The register itself is the
/// published ISO 3166-1 table the `rust_iso3166` crate carries — the same reading of that
/// register this workspace already makes of a country code elsewhere — rather than a list
/// restated here, so a code the standard assigns is admitted whether or not anyone thought of
/// it.
pub fn refused_user_location(user_location: Option<&WebSearchUserLocation>) -> Option<String> {
    let country = user_location.and_then(|location| location.country.as_deref())?;
    // The boundary walk has already refused a value outside the member's own
    // `@pattern ^[A-Za-z]{2}$` — an empty or whitespace-only one among them — so what reaches
    // here is two letters, and the only question left is whether the register assigns a
    // country to them.
    if ::rust_iso3166::from_alpha2(&country.to_ascii_uppercase()).is_some() {
        return None;
    }
    Some(format!(
        "userLocation.country must be a country code ISO 3166-1 alpha-2 assigns; \
         got {country}"
    ))
}

/// The refusal of a `filters.publishedDateFilter` whose window no page can fall inside, or
/// `None` for one that admits a window.
///
/// "Both bounds are optional, and both are inclusive[;] if `publishedAfter` is later than
/// `publishedBefore`, the request fails with a `ValidationException`" (source:
/// `smithy_query(query="shape", shape="PublishedDateFilter")`).
pub fn refused_published_date_filter(filters: Option<&WebSearchFilters>) -> Option<String> {
    let window = filters.and_then(|filters| filters.published_date_filter.as_ref())?;
    let after = window.published_after.as_ref()?;
    let before = window.published_before.as_ref()?;
    (instant_of(after) > instant_of(before)).then(|| {
        "filters.publishedDateFilter.publishedAfter must not be later than \
         filters.publishedDateFilter.publishedBefore"
            .to_string()
    })
}

/// One instant as the ordered pair its two wire fields make, so two publication times are
/// compared to the precision the timestamp carries.
fn instant_of(at: &::aws_smithy_types::DateTime) -> (i64, u32) {
    (at.secs(), at.subsec_nanos())
}

/// ONE page the index holds: where it is published, how it is titled, when it was published,
/// and its text.
#[derive(Debug, Clone)]
pub struct IndexedPage {
    /// The host the page is served from, which is what a `domainFilter` selects on.
    pub host: &'static str,
    /// The page's address, which a result reports as its `url`.
    pub url: &'static str,
    /// The page's title.
    pub title: &'static str,
    /// When the page was published, in seconds since the epoch, or `None` for a page whose
    /// publication time the index does not hold.
    pub published_at: Option<i64>,
    /// The page's own text, which a result's extract is a window of.
    pub text: &'static str,
}

/// The index one invocation searches: the pages this service holds, with no page a caller can
/// add and none it can remove.
///
/// It names the pages rather than owning a copy of them, so a handler can read the index OUT
/// of this service's store ([`Self::snapshot`]) and search it with the store released — one
/// caller's query is then never scanned while every other caller waits for the lock.
#[derive(Debug, Clone, Copy)]
pub struct WebIndex {
    pages: &'static [IndexedPage],
}

impl Default for WebIndex {
    /// The seeded index, named once per engine. See the module docs for what it covers and
    /// why its addresses are reserved names.
    fn default() -> Self {
        Self {
            pages: &INDEXED_PAGES,
        }
    }
}

impl WebIndex {
    /// The index itself, to be searched with this service's store released.
    pub fn snapshot(&self) -> Self {
        *self
    }

    /// How many pages the index holds.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Whether the index holds no page at all.
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// The ranked results one invocation reports: the pages of the index the request's
    /// `filters` admit, ordered best first and cut to `max_results`.
    ///
    /// The order is the share of the query's distinct terms a page carries, highest first; of
    /// two pages carrying the same share the more recently published comes first, a page whose
    /// publication time the index does not hold comes after both, and two pages that are still
    /// tied are ordered by address — so one query answers one order however the index is
    /// walked.
    ///
    /// The NEAREST pages are reported rather than only the ones a term of the query occurs
    /// in: the operation answers "a ranked list of results" bounded by `maxResults`, so how
    /// far down the ranking the answer reaches is decided by that cap and not by a relevance
    /// floor this emulator invented — the same reading the memory plane's relevance search
    /// makes of its own ranking ([`super::memory_record_relevance`]). A page carrying nothing
    /// of the query is therefore reported last, with the opening of its own text as its
    /// extract, which is what there is to show when the match is not in it.
    pub fn search(
        &self,
        search_query: &str,
        filters: Option<&WebSearchFilters>,
        max_results: usize,
    ) -> Vec<WebSearchResult> {
        // Both caller-chosen factors are bounded HERE as well as refused before this is
        // reached ([`refused_search_query`]), so no scan of the index and no allocation of
        // this search is ever proportional to more than the bound, whoever calls this: the
        // query is read up to [`MAX_WEB_SEARCH_QUERY_CHARS`] characters before it is tokenised at
        // all, which caps the terms it can name at [`MAX_WEB_SEARCH_QUERY_TERMS`].
        let read: String = search_query.chars().take(MAX_WEB_SEARCH_QUERY_CHARS).collect();
        let terms = query_terms(&read);
        let max_results = max_results.min(MAX_WEB_SEARCH_RESULTS);
        let bounds = WindowBounds {
            max_chars: EXTRACT_CHARS,
            lead_chars: EXTRACT_LEAD_CHARS,
            max_spans: EXTRACT_MAX_SPANS,
        };
        let mut ranked: Vec<(RankKey, WebSearchResult)> = self
            .pages
            .iter()
            .filter(|page| admitted(page, filters))
            .map(|page| {
                let matched = match_document(
                    DocumentFields {
                        name: page.url,
                        title: page.title,
                        body: Some(page.text),
                    },
                    &terms,
                    bounds,
                );
                let (score, extract) = match matched {
                    Some(matched) => (matched.score, matched.excerpt.text),
                    // Nothing of the query is in this page, so there is no match to open the
                    // window at: the extract is the opening of the page's own text.
                    None => (
                        0.0,
                        SearchableText::new(page.text).window(&[], bounds).text,
                    ),
                };
                (
                    rank_key(score, page),
                    WebSearchResult {
                        title: Some(page.title.to_string()),
                        url: Some(page.url.to_string()),
                        text: extract,
                        published_at: page
                            .published_at
                            .map(::aws_smithy_types::DateTime::from_secs),
                    },
                )
            })
            .collect();
        ranked.sort_by(|left, right| left.0.cmp(&right.0));
        ranked
            .into_iter()
            .take(max_results)
            .map(|(_, result)| result)
            .collect()
    }
}

/// What orders one matched page against another, compared ASCENDING so the best result sorts
/// first: the score REVERSED (a higher share of the query first), the publication time
/// reversed (the more recent first, and a page of unknown publication time after both,
/// because `None` sorts before `Some` and the reversal puts it last), then the address.
type RankKey = (
    ::std::cmp::Reverse<OrderedScore>,
    ::std::cmp::Reverse<Option<i64>>,
    &'static str,
);

/// The ordering key of one matched page. See [`RankKey`].
fn rank_key(score: f64, page: &IndexedPage) -> RankKey {
    (
        ::std::cmp::Reverse(OrderedScore(score)),
        ::std::cmp::Reverse(page.published_at),
        page.url,
    )
}

/// A match score, ordered totally.
///
/// The share of a query's terms a page carries is a ratio of two counts, so it is never NaN;
/// `total_cmp` is what gives that ratio a total order without the partial comparison a float
/// otherwise has.
#[derive(PartialEq)]
struct OrderedScore(f64);

impl Eq for OrderedScore {}

impl PartialOrd for OrderedScore {
    fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OrderedScore {
    fn cmp(&self, other: &Self) -> ::std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Whether `filters` admit this page at all, asked BEFORE the page's text is searched.
///
/// `include` is "the domains to return results from[;] results from other domains are not
/// returned" and `exclude` is "the domains to never return results from", and of the two the
/// exclusion wins: a page under a domain both lists is one the request also said never to
/// report. A `publishedDateFilter` admits a page whose publication time falls inside its
/// bounds, both of them inclusive; a page whose publication time the index does not hold
/// cannot be shown to fall inside a stated bound, so a filter that states one does not admit
/// it (source: `smithy_query(query="shape", shape="DomainFilter,PublishedDateFilter")`).
///
/// Each list is read up to [`MAX_DOMAIN_FILTER_DOMAINS`] entries — the bound the model states
/// on it and [`refused_domain_filter`] refuses past — so the cost of this question is a
/// constant of this crate and not a length a request chooses.
fn admitted(page: &IndexedPage, filters: Option<&WebSearchFilters>) -> bool {
    let Some(filters) = filters else {
        return true;
    };
    if let Some(domains) = filters.domain_filter.as_ref() {
        if let Some(include) = domains.include.as_ref() {
            if !include
                .iter()
                .take(MAX_DOMAIN_FILTER_DOMAINS)
                .any(|domain| covers_host(domain, page.host))
            {
                return false;
            }
        }
        if let Some(exclude) = domains.exclude.as_ref() {
            if exclude
                .iter()
                .take(MAX_DOMAIN_FILTER_DOMAINS)
                .any(|domain| covers_host(domain, page.host))
            {
                return false;
            }
        }
    }
    let Some(window) = filters.published_date_filter.as_ref() else {
        return true;
    };
    if window.published_after.is_none() && window.published_before.is_none() {
        return true;
    }
    let Some(published_at) = page.published_at else {
        return false;
    };
    let published_at = (published_at, 0u32);
    window
        .published_after
        .as_ref()
        .is_none_or(|after| published_at >= instant_of(after))
        && window
            .published_before
            .as_ref()
            .is_none_or(|before| published_at <= instant_of(before))
}

/// Whether a domain a filter names covers `host`: the host itself, or any subdomain of it —
/// "a root domain also matches its subdomains[;] for example, `example.com` also matches
/// `docs.example.com`" (source: `smithy_query(query="shape", shape="DomainFilter")`). A
/// domain name is compared case-insensitively, as the DNS names it is.
fn covers_host(domain: &str, host: &str) -> bool {
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == domain
        || host
            .strip_suffix(&domain)
            .is_some_and(|parent| parent.ends_with('.'))
}

/// The pages the index holds. See the module docs for what the set covers and why every
/// address is a name reserved for documentation.
const INDEXED_PAGES: [IndexedPage; 10] = [
    IndexedPage {
        host: "docs.example.com",
        url: "https://docs.example.com/agents/runtime",
        title: "What an agent runtime is",
        // 2026-01-15T00:00:00Z
        published_at: Some(1_768_435_200),
        text: "An agent runtime hosts the code of one agent and serves its invocations. Each \
               invocation runs under a runtime session, and the session keeps the state the \
               agent accumulates while a caller keeps talking to it. A runtime scales with the \
               sessions it is holding open, and a session ends when the caller stops it or its \
               idle window runs out.",
    },
    IndexedPage {
        host: "docs.example.com",
        url: "https://docs.example.com/tools/web-search",
        title: "Using a managed web search tool from an agent",
        // 2025-11-02T00:00:00Z
        published_at: Some(1_762_041_600),
        text: "A managed web search tool answers a query with a ranked list of pages. Each \
               result carries the page title, its address, an extract of the text the query \
               matched and, when it is known, the time the page was published. A caller can \
               narrow a search to a set of domains, exclude domains it does not trust, and ask \
               only for pages published inside a window.",
    },
    IndexedPage {
        host: "docs.example.com",
        url: "https://docs.example.com/agents/memory",
        title: "Memory for agents",
        // 2025-06-10T00:00:00Z
        published_at: Some(1_749_513_600),
        text: "An agent remembers across sessions by writing events into a memory container \
               and reading long-term records back out of it. A record is extracted from the \
               events of a session and filed under a namespace, and an agent retrieves the \
               records of one namespace when it needs what it learned there.",
    },
    IndexedPage {
        host: "docs.example.com",
        url: "https://docs.example.com/retrieval-guide",
        title: "A field guide to retrieval for agents",
        // The index holds no publication time for this page, so `publishedAt` is absent on
        // any result reporting it.
        published_at: None,
        text: "Retrieval puts the documents an agent needs in front of it before it answers. \
               A retrieval step ranks stored text against the question the agent was asked and \
               hands the agent the extracts that matched, which keeps the answer tied to \
               something the system actually holds.",
    },
    IndexedPage {
        host: "blog.example.net",
        url: "https://blog.example.net/code-interpreter-sandboxes",
        title: "Code interpreter sandboxes, and what they may touch",
        // 2024-09-21T00:00:00Z
        published_at: Some(1_726_876_800),
        text: "A code interpreter runs the program an agent wrote inside a sandbox with no \
               network and a filesystem of its own. The session that owns the sandbox keeps \
               the files a program writes, so a later invocation reads what an earlier one \
               left, and the sandbox is torn down with the session.",
    },
    IndexedPage {
        host: "blog.example.net",
        url: "https://blog.example.net/choosing-an-agent-framework",
        title: "Choosing an agent framework",
        // 2026-02-03T00:00:00Z
        published_at: Some(1_770_076_800),
        text: "Frameworks differ in how much of the agent loop they own. Some hand you the \
               loop and let you drive the model yourself; others run the loop, call the tools \
               an agent asks for and give the runtime back only the finished turn. Pick by how \
               much of the loop you want to keep.",
    },
    IndexedPage {
        host: "example.net",
        url: "https://example.net/browser-automation",
        title: "Browser automation for agents",
        // 2024-01-11T00:00:00Z
        published_at: Some(1_704_931_200),
        text: "An agent that has to use a web page drives a browser session: it navigates, \
               reads the page, clicks and types, and the session records what it did. The \
               browser runs away from the agent's own process, so the page cannot reach the \
               agent and the agent only sees what it asked the browser for.",
    },
    IndexedPage {
        host: "www.example.org",
        url: "https://www.example.org/observability-for-agent-runtimes",
        title: "Observability for agent runtimes",
        // 2025-03-30T00:00:00Z
        published_at: Some(1_743_292_800),
        text: "A runtime that serves agents is observed by its spans, its logs and the counts \
               of the sessions it holds open. A trace of one invocation shows which tools the \
               agent called and how long each call took, which is what tells you whether a \
               slow answer was the model or a tool.",
    },
    IndexedPage {
        host: "www.example.org",
        url: "https://www.example.org/search-ranking-basics",
        title: "Search ranking basics",
        // 2023-05-05T00:00:00Z
        published_at: Some(1_683_244_800),
        text: "A ranked list answers a query with the documents carrying most of what the \
               query asked about, best first. Ranking a page is a question about the page and \
               the query together: how much of the query the page carries, and where in the \
               page it carries it, which is also what decides the extract a result is shown \
               with.",
    },
    IndexedPage {
        host: "example.com",
        url: "https://example.com/security/reviewing-agents",
        title: "Reviewing the security of an agent",
        // 2026-03-08T00:00:00Z
        published_at: Some(1_772_928_000),
        text: "Review an agent by what it may reach rather than by what it says. List the \
               tools the agent is allowed to call, the permissions in force on the role it \
               runs under and the data each tool can read, and the review follows from that \
               list.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{DomainFilter, PublishedDateFilter};

    /// The filters a case applies, built from the domains and the window it names.
    fn filters(
        include: Option<&[&str]>,
        exclude: Option<&[&str]>,
        after: Option<i64>,
        before: Option<i64>,
    ) -> WebSearchFilters {
        let domains = (include.is_some() || exclude.is_some()).then(|| DomainFilter {
            include: include.map(|domains| domains.iter().map(|d| (*d).to_string()).collect()),
            exclude: exclude.map(|domains| domains.iter().map(|d| (*d).to_string()).collect()),
        });
        let window = (after.is_some() || before.is_some()).then(|| PublishedDateFilter {
            published_after: after.map(::aws_smithy_types::DateTime::from_secs),
            published_before: before.map(::aws_smithy_types::DateTime::from_secs),
        });
        WebSearchFilters {
            domain_filter: domains,
            published_date_filter: window,
        }
    }

    /// The addresses a search reports, in the order it reported them.
    fn addresses(results: &[WebSearchResult]) -> Vec<String> {
        results
            .iter()
            .map(|result| result.url.clone().unwrap_or_default())
            .collect()
    }

    /// A query is answered with the pages the index holds, best first: a page carrying a term
    /// of the query ranks above one carrying none, and every result carries an extract of its
    /// own text.
    #[test]
    fn a_query_reports_the_pages_the_index_holds_best_first() {
        let index = WebIndex::default();
        // The rows differ along what the rule generalises over: how many of the index's
        // pages carry the query, the letter case and the punctuation the query was typed
        // with, and a query no page carries a term of at all.
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "one page only",
                "sandbox",
                Some("https://blog.example.net/code-interpreter-sandboxes"),
            ),
            ("several pages", "agent", None),
            ("case and punctuation", "SANDBOX!", Some("https://blog.example.net/code-interpreter-sandboxes")),
            ("a term no page carries", "zzzznotapage", None),
        ];
        for (case, query, best) in cases {
            let results = index.search(query, None, DEFAULT_WEB_SEARCH_MAX_RESULTS);
            let reported = addresses(&results);
            // How far the answer reaches is the cap, not a relevance floor, so every page the
            // filters admit is ranked.
            assert_eq!(
                results.len(),
                index.len(),
                "case {case:?}: expected the whole index ranked under the default cap, got \
                 {reported:?}"
            );
            if let Some(best) = best {
                assert_eq!(
                    reported.first().map(String::as_str),
                    Some(best),
                    "case {case:?}: expected {best} first, got {reported:?}"
                );
            }
            for result in &results {
                assert!(
                    !result.text.is_empty(),
                    "case {case:?}: every result carries an extract, got {result:?}"
                );
            }
        }
    }

    /// A page carrying more of the query outranks one carrying less of it.
    #[test]
    fn the_ranking_follows_the_share_of_the_query_a_page_carries() {
        let index = WebIndex::default();
        let results = index.search("sandbox session", None, DEFAULT_WEB_SEARCH_MAX_RESULTS);
        let reported = addresses(&results);
        assert_eq!(
            reported.first().map(String::as_str),
            Some("https://blog.example.net/code-interpreter-sandboxes"),
            "case \"both terms first\": the page carrying both terms must rank first, got \
             {reported:?}"
        );
        assert!(
            reported.len() > 1,
            "case \"both terms first\": pages carrying one term are still reported, got \
             {reported:?}"
        );
        // A page carrying nothing of the query is reported after every page that carries
        // something of it.
        let last = reported.last().cloned().unwrap_or_default();
        let carries = INDEXED_PAGES
            .iter()
            .find(|page| page.url == last)
            .map(|page| {
                let text = page.text.to_ascii_lowercase();
                let title = page.title.to_ascii_lowercase();
                ["sandbox", "session"]
                    .iter()
                    .any(|term| text.contains(term) || title.contains(term))
            })
            .unwrap_or(true);
        assert!(
            !carries,
            "case \"least relevant last\": the last result must carry nothing of the query, got \
             {last:?}"
        );
    }

    /// `maxResults` bounds the list however many pages matched.
    #[test]
    fn max_results_bounds_the_reported_list() {
        let index = WebIndex::default();
        let unbounded = index
            .search("agent", None, DEFAULT_WEB_SEARCH_MAX_RESULTS)
            .len();
        assert!(
            unbounded > 2,
            "case \"a common term\": the index must hold more matches than the cap under test, \
             got {unbounded}"
        );
        for cap in [1usize, 2, 3] {
            let reported = index.search("agent", None, cap).len();
            assert_eq!(
                reported, cap,
                "case \"cap {cap}\": expected {cap} results out of {unbounded}, got {reported}"
            );
        }
    }

    /// The domain filter selects by root domain and its subdomains, and an exclusion wins
    /// over an inclusion.
    #[test]
    fn the_domain_filter_selects_a_root_domain_and_its_subdomains() {
        let index = WebIndex::default();
        /// One row: the case, the filters, and whether every reported address must be under
        /// the host the row names (and that at least one was reported).
        struct Row<'a> {
            case: &'a str,
            filters: WebSearchFilters,
            every_host_ends_with: Option<&'a str>,
            expect_results: bool,
        }
        let cases: Vec<Row<'_>> = vec![
            Row {
                case: "a root domain matches its subdomains",
                filters: filters(Some(&["example.com"]), None, None, None),
                every_host_ends_with: Some("example.com"),
                expect_results: true,
            },
            Row {
                case: "a subdomain matches only itself",
                filters: filters(Some(&["docs.example.com"]), None, None, None),
                every_host_ends_with: Some("docs.example.com"),
                expect_results: true,
            },
            Row {
                case: "a domain the index holds no page under reports nothing",
                filters: filters(Some(&["nothing.example.org"]), None, None, None),
                every_host_ends_with: None,
                expect_results: false,
            },
            Row {
                case: "an exclusion drops the domain it names",
                filters: filters(None, Some(&["example.com"]), None, None),
                every_host_ends_with: None,
                expect_results: true,
            },
            Row {
                case: "an exclusion wins over an inclusion of the same domain",
                filters: filters(Some(&["example.com"]), Some(&["example.com"]), None, None),
                every_host_ends_with: None,
                expect_results: false,
            },
        ];
        for row in cases {
            let case = row.case;
            let results = index.search("agent retrieval", Some(&row.filters), 25);
            let reported = addresses(&results);
            assert_eq!(
                !reported.is_empty(),
                row.expect_results,
                "case {case:?}: expected results {}, got {reported:?}",
                row.expect_results
            );
            if let Some(suffix) = row.every_host_ends_with {
                assert!(
                    reported
                        .iter()
                        .all(|url| url.contains(&format!("://{suffix}/"))
                            || url.contains(&format!(".{suffix}/"))),
                    "case {case:?}: every result must be under {suffix}, got {reported:?}"
                );
            }
            if case == "an exclusion drops the domain it names" {
                assert!(
                    reported.iter().all(|url| !url.contains("example.com")),
                    "case {case:?}: no result may be under the excluded domain, got \
                     {reported:?}"
                );
            }
        }
    }

    /// The publication window selects by publication time, inclusive at both bounds, and a
    /// page whose publication time the index does not hold is not reported under a window.
    #[test]
    fn the_publication_window_selects_by_publication_time() {
        let index = WebIndex::default();
        let undated = "https://docs.example.com/retrieval-guide";
        // Published 2025-11-02T00:00:00Z, which both bounds below name exactly.
        let boundary = 1_762_041_600;
        let on_the_bound = "https://docs.example.com/tools/web-search";

        let after = index.search("agent retrieval search", Some(&filters(None, None, Some(boundary), None)), 25);
        let reported = addresses(&after);
        assert!(
            reported.iter().any(|url| url == on_the_bound),
            "case \"publishedAfter is inclusive\": the page published at the bound must be \
             reported, got {reported:?}"
        );
        assert!(
            reported.iter().all(|url| url != undated),
            "case \"publishedAfter is inclusive\": a page of unknown publication time is not \
             reported under a window, got {reported:?}"
        );

        let before = index.search("agent retrieval search", Some(&filters(None, None, None, Some(boundary))), 25);
        let reported = addresses(&before);
        assert!(
            reported.iter().any(|url| url == on_the_bound),
            "case \"publishedBefore is inclusive\": the page published at the bound must be \
             reported, got {reported:?}"
        );

        let window = index.search(
            "agent retrieval search",
            Some(&filters(None, None, Some(boundary), Some(boundary))),
            25,
        );
        let reported = addresses(&window);
        assert_eq!(
            reported,
            vec![on_the_bound.to_string()],
            "case \"a window of one instant\": only the page published at that instant is \
             reported, got {reported:?}"
        );
    }

    /// What one invocation may spend is bounded before it is spent: a query longer than the
    /// member admits and a filter list naming more domains than it admits are each refused,
    /// and a value at the bound is admitted.
    #[test]
    fn the_size_of_what_one_invocation_reads_is_bounded() {
        // The rows differ along the member sized and where the size falls against its bound.
        let queries: Vec<(&str, usize, bool)> = vec![
            ("one character", 1, false),
            ("at the bound", MAX_WEB_SEARCH_QUERY_CHARS, false),
            ("one past the bound", MAX_WEB_SEARCH_QUERY_CHARS + 1, true),
            ("far past the bound", MAX_WEB_SEARCH_QUERY_CHARS * 64, true),
        ];
        for (case, characters, refused) in queries {
            let query = "a ".repeat(characters.div_ceil(2));
            let query: String = query.chars().take(characters).collect();
            let answered = refused_search_query(&query);
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused {refused} for {characters} characters, got \
                 {answered:?}"
            );
        }

        let domain_lists: Vec<(&str, usize, bool)> = vec![
            ("one domain", 1, false),
            ("at the bound", MAX_DOMAIN_FILTER_DOMAINS, false),
            ("one past the bound", MAX_DOMAIN_FILTER_DOMAINS + 1, true),
        ];
        for (case, count, refused) in domain_lists {
            let listed: Vec<String> = (0..count).map(|at| format!("h{at}.example.org")).collect();
            for (side, filters) in [
                (
                    "include",
                    WebSearchFilters {
                        domain_filter: Some(DomainFilter {
                            include: Some(listed.clone()),
                            exclude: None,
                        }),
                        published_date_filter: None,
                    },
                ),
                (
                    "exclude",
                    WebSearchFilters {
                        domain_filter: Some(DomainFilter {
                            include: None,
                            exclude: Some(listed.clone()),
                        }),
                        published_date_filter: None,
                    },
                ),
            ] {
                let answered = refused_domain_filter(Some(&filters));
                assert_eq!(
                    answered.is_some(),
                    refused,
                    "case {case:?} on {side:?}: expected refused {refused} for {count} domains, \
                     got {answered:?}"
                );
            }
        }

        // However much a caller asks for, one answer reports at most the modelled maximum.
        let index = WebIndex::default();
        let reported = index.search("agent", None, usize::MAX).len();
        assert!(
            reported <= MAX_WEB_SEARCH_RESULTS,
            "case \"a cap past the maximum\": expected at most {MAX_WEB_SEARCH_RESULTS} results, \
             got {reported}"
        );
    }

    /// A publication window whose bounds cross is refused, and one that does not is admitted.
    #[test]
    fn a_crossed_publication_window_is_refused() {
        // The rows differ along which bounds the window states and how they are ordered.
        let cases: Vec<(&str, Option<i64>, Option<i64>, bool)> = vec![
            ("after is later than before", Some(200), Some(100), true),
            ("the bounds are equal", Some(100), Some(100), false),
            ("after is earlier than before", Some(100), Some(200), false),
            ("one bound only", Some(100), None, false),
            ("no bound at all", None, None, false),
        ];
        for (case, after, before, refused) in cases {
            let window = filters(None, None, after, before);
            let answered = refused_published_date_filter(Some(&window));
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused {refused}, got {answered:?}"
            );
        }
    }

    /// A `userLocation.country` is read against the ISO 3166-1 register: a code it assigns is
    /// admitted, and one it does not is refused.
    #[test]
    fn a_user_location_is_read_against_the_iso_register() {
        // The rows differ along what the register says about the value: codes it assigns
        // (including one no example cites), the exceptionally reserved and user-assigned
        // codes the model names, and a user-assigned range it leaves open.
        let cases: Vec<(&str, Option<&str>, bool)> = vec![
            ("an assigned code", Some("US"), false),
            ("another assigned code", Some("NZ"), false),
            ("an assigned code in lower case", Some("jp"), false),
            ("the reserved code UK", Some("UK"), true),
            ("the user-assigned code XK", Some("XK"), true),
            ("a user-assigned code", Some("AA"), true),
            ("no country at all", None, false),
        ];
        for (case, country, refused) in cases {
            let location = WebSearchUserLocation {
                country: country.map(str::to_string),
            };
            let answered = refused_user_location(Some(&location));
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused {refused}, got {answered:?}"
            );
        }
        assert!(
            refused_user_location(None).is_none(),
            "case \"an omitted userLocation\": an omitted value is treated as absent"
        );
    }

    /// The tool ARN is the one the operation's documentation names, with the region and the
    /// tool identifier the request carried.
    #[test]
    fn the_tool_arn_is_the_published_one() {
        for (case, region, id, expected) in [
            (
                "the managed tool",
                "us-east-1",
                WEB_SEARCH_TOOL_ID,
                "arn:aws:bedrock-agentcore:us-east-1:aws:tool/web-search.v1",
            ),
            (
                "another region",
                "eu-west-2",
                WEB_SEARCH_TOOL_ID,
                "arn:aws:bedrock-agentcore:eu-west-2:aws:tool/web-search.v1",
            ),
        ] {
            let actual = web_search_tool_arn(region, id);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }
}
