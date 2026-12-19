Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-discovery.record-type-eq-and-ne-filters-partition-the-index agent-discovery.search-pages-resume-where-the-previous-page-ended agent-discovery.filter-condition-and-value-count-limits-rejected
Issue-Shape-Id: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Key: agent-discovery.record-type-eq-and-ne-filters-partition-the-index|run#4|AssertionError|assert len(types) >= 2, f"the unfiltered search holds records of {len(types)} type(s), expected at least 2"
Issue-Key: agent-discovery.search-pages-resume-where-the-previous-page-ended|_page_of_ten#2|AssertionError|assert len(records) == 2 * _PAGE, (
Issue-Key: agent-discovery.filter-condition-and-value-count-limits-rejected|run#4|AssertionError|assert len(types) >= 2, f"the unfiltered search holds records of {len(types)} type(s), expected at least 2"
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Trace-Services: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: bc8b625f1f3b1b063daeb9945a737bde908b5219

# SearchPublicRecords serves an empty public-record index: every unfiltered search returns zero records, so filtering and pagination cannot be exercised

> _Note: this issue was identified against the code base at commit `bc8b625f1f3b1b063daeb9945a737bde908b5219`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchPublicRecords

## Description
One root cause, grounded in all three failing behavioral checks of this service.

Cause 1 of 1: the agent-discovery public-record index is never populated, so SearchPublicRecords answers every request — including an unfiltered one with no `filters` and no `searchQuery` — with HTTP 200 and `{"records": []}`.

  AWS: SearchPublicRecords is documented (Smithy: com.amazonaws.agentdiscovery#SearchPublicRecords) as "Search public agent records across the authoritative + crawler indexes. Hybrid keyword + neural ranking, merged and fused (weighted RRF), with filters, org governance policy, and descriptor-visibility enforcement applied server-side. Public, authenticated (D-1)." It is the service's only bound operation, it is `@readonly`, and the model declares NO operation by which a caller publishes a record — the index is authoritative/crawler-populated on the service side. The model gives SearchPublicRecordsResponse$records as `@required` (PublicRecordList) with `nextToken` (len 1..2048) for paging, `maxResults` `@range{1,100}` ("Max records per page. Default 20, max 100"), and PublicRecord carries `@required` `identifier`, `displayName`, `recordType` (enum RecordType: "The kind of resource the record describes, such as an agent, a tool, or a skill"), plus optional `domain`, `descriptors`, `trustManifests`, `recordVersion`, `createdAt`, `updatedAt`. Recorded behavior for this surface: an unfiltered search against AWS returns a full page of records (maxResults=10 yields 10 distinct identifiers) spanning at least two distinct `recordType` values, and a full first page carries a `nextToken` that continues the same result set.

  Emulator: the search handler reads `index.records()` and that index is always empty, so `matching` is always empty: `records` serializes as `[]`, `nextToken` is never minted (`served < matching.len()` is never true), and no record exists for any filter to admit or exclude. The three replayed checks all fail on their first read — "the unfiltered search holds records of 0 type(s), expected at least 2" (twice) and "an unfiltered search with maxResults=10 returned 0 records, expected a full page of 10".

  Why: a client of the global discovery index gets a permanently empty directory. Discovery returns nothing to resolve, so every downstream flow that looks an agent/tool/skill up by type, domain or identifier silently finds no candidate rather than failing loudly. Nothing built on this surface can be exercised at all: no `recordType` `$eq`/`$ne` partition, no `$in`/`$or` filter narrowing, no `nextToken` paging — every one of those degenerates to an empty page, and the whole accepted-filter half of the operation (as opposed to its refusal half) is unobservable.

  Fix: the service's state/seeding, not the handler's walk. `ComAmazonawsAgentdiscoveryBelfryglobaldpState` derives `Default` with an empty `records: Vec<PublicRecord>` and the only writer is the `insert_record` ingest seam, which nothing in the crate ever calls; the service must stand its authoritative/crawler index up at construction (or wire the ingest seam to whatever populates it) so a search has records to rank, filter and page. The index must hold enough records, with at least two distinct `recordType` values and records carrying a `domain`, for a page of ten and a `nextToken` to exist. The handler's ranking, filter evaluation and token minting in `handle` appear correct and need no change for this cause.

  Note on scope: the open issue 20261217T035332Z-agent-discovery-searchpublicrecords-filter-bounds-refusals-use-non-aws-wording.md covers the WORDING of filter-bounds ValidationExceptions and one over-strict refusal. It does not cover this cause — these checks never reach a refusal assertion, they fail on the empty index first — and fixing the wording alone leaves all three checks failing.

  Traces: agent-discovery.record-type-eq-and-ne-filters-partition-the-index, agent-discovery.search-pages-resume-where-the-previous-page-ended, agent-discovery.filter-condition-and-value-count-limits-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 against the emulator: agent-discovery 0/3 passed (0%), 3 mismatched.

1. [mismatch] agent-discovery.record-type-eq-and-ne-filters-partition-the-index
   AssertionError: the unfiltered search holds records of 0 type(s), expected at least 2
   (check_agent_discovery_record_type_eq_and_ne_filters_partition_the_index.py line 46, after paging a full unfiltered search_public_records with maxResults=100)

2. [mismatch] agent-discovery.search-pages-resume-where-the-previous-page-ended
   AssertionError: an unfiltered search with maxResults=10 returned 0 records, expected a full page of 10
   (check_agent_discovery_search_pages_resume_where_the_previous_page_ended.py line 25)

3. [mismatch] agent-discovery.filter-condition-and-value-count-limits-rejected
   AssertionError: the unfiltered search holds records of 0 type(s), expected at least 2
   (check_agent_discovery_filter_condition_and_value_count_limits_rejected.py line 72) — this check's later assertions on the $or/$in bound refusals are never reached.

Expected (AWS / recorded): HTTP 200 whose `records` list holds a full page of distinct records spanning >= 2 `recordType` values, with a `nextToken` string of 1-2048 characters on a full first page.
Actual (emulator): HTTP 200 with `records: []` and no `nextToken`, for every request shape tried (no filters, maxResults=100, maxResults=10, maxResults=5).

Emulator source: services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/state.rs lines 16-25 — `#[derive(Debug, Default)] struct ComAmazonawsAgentdiscoveryBelfryglobaldpState { records: Vec<PublicRecord>, page_token_key: PageTokenKey }`, i.e. the index starts empty; lines 27-50 — the sole writer `insert_record` has no caller anywhere in the crate; src/lib.rs lines 10-21 — no seed module and no construction-time population. services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs lines 203-229 — `for record in index.records()` is the only source of matches, so an empty index forces `records: []` and suppresses `next_token`.

Model citations: smithy_query(query="operation", operation="SearchPublicRecords") — POST /records/search, success 200, output `records` @required PublicRecordList + `nextToken` len 1..2048, paginated {inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: records}; smithy_query(query="shape", shape="PublicRecord") — @required identifier/displayName/recordType, optional domain (pattern ^(?=.{1,253}$)...), descriptors, trustManifests, recordVersion, createdAt, updatedAt; smithy_query(query="doc", shape="SearchPublicRecords") — "Search public agent records across the authoritative + crawler indexes ... Public, authenticated (D-1)."

## Steps to Reproduce
1. Boot the emulator from this checkout and point a client at the agent-discovery service in us-east-1.
2. Call SearchPublicRecords with no `filters` and no `searchQuery`, maxResults=100, paging on `nextToken` until it is absent (POST /records/search).
   Expected: at least one full page of records, spanning at least two distinct `recordType` values.
   Actual: HTTP 200 with `{"records": []}` and no `nextToken` — zero records, zero record types.
3. Call SearchPublicRecords with maxResults=10, no filters.
   Expected: 10 distinct records and a `nextToken` string of 1-2048 characters while more remain.
   Actual: HTTP 200 with `records: []`.
4. Replay the three behavioral checks listed in trace_ids: each fails on its first unfiltered read, before any filter or pagination assertion is reached.
