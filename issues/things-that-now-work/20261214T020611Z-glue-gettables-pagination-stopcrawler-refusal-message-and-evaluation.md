Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-tsd-next-token-reused-across-databases glue-crawler-stop-not-running glue-data-quality-ruleset-evaluation-run-cancel-and-recancel glue-data-quality-ruleset-evaluation-run-scores-own-table
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetTables|2xx->2xx|$.NextToken
Issue-Key: glue|GetTables|2xx->2xx|$.TableList[*]
Issue-Key: glue|StopCrawler|4xx->4xx|$.Message
Issue-Key: glue|GetDataQualityRulesetEvaluationRun|2xx->2xx|$.AdditionalRunOptions.Engine
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: ebc14a6440aa8d21c303cf81471060ed34c59d63

# Glue GetTables pagination, StopCrawler refusal message and evaluation-run Engine diverge

> _Note: this issue was identified against the code base at commit `ebc14a6440aa8d21c303cf81471060ed34c59d63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
Four distinct net-new Glue causes, bundled because they all belong to the same service and all land in Glue read/refusal response construction. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: GetTables mints a NextToken that is not AWS-shaped.
AWS: Smithy: GetTables is @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}; GetTablesResponse.NextToken targets com.amazonaws.glue#Token (plain string, no modeled length/pattern), so the token's content is recorded behavior only. The recording shows a long opaque continuation token for the catalog getters, and the fixture asserts it by SHAPE rather than by literal value. The emulator's token does not satisfy that shape.
Emulator: returns NextToken as a bare 32-character lowercase hex digest (an md5-style state key, e.g. a value of the form [0-9a-f]{32}).
Why: a client that persists or logs a Glue continuation token, or that validates/round-trips it through tooling expecting AWS's opaque long-form token, sees a token that is structurally unlike anything Glue ever emits; anything that asserts on the token format, or that sizes buffers/columns from the observed AWS shape, breaks against the emulator while working against AWS. The token also leaks that it is a raw internal state key.
Fix: the token minting used by the Glue catalog getters (the GetTables handler's pagination/token encoder in the Glue state layer) must emit a token in the AWS shape rather than returning the internal page key verbatim. Note: an existing open issue '20261209T190429Z-glue-mints-pagination-tokens-run-ids-graph-node.md' covers the same CLASS of defect for other identifiers, but it does not carry this divergence key, so this GetTables cause is not owned by it and must be fixed and re-replayed here.
Traces: glue-cflog-get-tables-paginated-and-filtered#task#6 (also glue-tsd-next-token-reused-across-databases#task#8).

Cause 2 of 4: GetTables ignores the page size on a continuation request and terminates pagination a page early.
AWS: Smithy: GetTables.MaxResults targets CatalogGetterPageSize with @range min 1 max 100 and is the @paginated pageSize; the recording shows AWS honouring MaxResults on EVERY page, including a page fetched with a NextToken, and returning a further NextToken while more tables remain.
Emulator: on the continuation request it returns the whole remainder of the table list in one response (the recorded page plus an extra TableList entry) and omits NextToken, ending the iteration one page early.
Why: a client paging the catalog with MaxResults receives pages larger than it asked for, so any consumer that sizes its batch from MaxResults over-reads; worse, the premature absence of NextToken is indistinguishable from end-of-results, so a client that pages until NextToken disappears silently gets a different page partition than AWS gives it, and generic paginators that assert page length <= MaxResults fail.
Fix: the GetTables handler's pagination (applying MaxResults when resuming from a NextToken, and emitting NextToken whenever unreturned tables remain) in the Glue catalog state/handler.
Traces: glue-cflog-get-tables-paginated-and-filtered#task#7.

Cause 3 of 4: StopCrawler's not-running refusal carries an emulator-authored message.
AWS: Smithy: StopCrawler errors include CrawlerNotRunningException (client error, HTTP 400) whose single member is Message ("A message describing the problem"); the recorded refusal is HTTP 400 with that error and the message 'Crawler with name <crawlerName> is not running'. Fixed text: 'Crawler with name ' ... ' is not running' (no trailing period); the only variable part is the crawler name, taken from the request's Name member.
Emulator: answers HTTP 400 with the message 'Crawler is not running.' - it drops the crawler name entirely and adds a trailing period.
Why: the crawler name is the only thing that tells a caller WHICH crawler in a batch stop was not running, so a client that surfaces or parses the message loses that identification; message text is a requirement for an error class, and this wording never appears in AWS.
Fix: the StopCrawler handler's CrawlerNotRunningException construction - interpolate the requested crawler name into AWS's wording instead of emitting a constant string.
Traces: glue-crawler-stop-not-running#task#7.

Cause 4 of 4: GetDataQualityRulesetEvaluationRun reports AdditionalRunOptions.Engine as SPARK.
AWS: recorded behavior only - the on-disk Smithy model's DataQualityEvaluationRunAdditionalRunOptions declares CloudWatchMetricsEnabled, ResultsS3Prefix, CompositeRuleEvaluationMethod, CustomLogGroupPrefix, RowLevelResults, ProfilingResults, ObservationScope, ObservationMode, DataQualityRuleResults and ObservationResults, and does NOT declare Engine, so the member is unmodeled. The recording shows AWS echoing AdditionalRunOptions.Engine with the value 'GLUE' (HTTP 200) for a ruleset evaluation run started without an explicit engine.
Emulator: serves HTTP 200 with AdditionalRunOptions.Engine = 'SPARK'.
Why: a client that branches on the engine reported for a data-quality evaluation run (for example to decide how to fetch results or which limits apply) takes the wrong branch, and a round-trip assertion on the run's own run options fails even though the run was created the same way.
Fix: the default/echo value for AdditionalRunOptions.Engine in the data-quality evaluation-run state and the GetDataQualityRulesetEvaluationRun serializer.
Traces: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#11 (also ...#task#13 and glue-data-quality-ruleset-evaluation-run-scores-own-table#task#10).

## Evidence
Cause 1 - fixture glue-cflog-get-tables-paginated-and-filtered, step task#6, GetTables, status 200 expected / 200 actual: '$.NextToken: value_mismatch (expected <shaped-not-asserted>, got 893f14b336a12b0afc3a953ac5264c93)'. Cluster also covers glue-tsd-next-token-reused-across-databases#task#8. The recorded token is asserted by shape; a bare 32-hex digest does not match it.

Cause 2 - fixture glue-cflog-get-tables-paginated-and-filtered, step task#7, GetTables, status 200 expected / 200 actual: '$.NextToken: missing (expected <shaped-not-asserted>, got None)' and '$.TableList[1]: extra (expected None, got {...one further table...})'. Expected: one table on this page plus a continuation token; actual: two tables and no token.

Cause 3 - fixture glue-crawler-stop-not-running, step task#7, StopCrawler, status 400 expected / 400 actual: '$.Message: value_mismatch (expected "Crawler with name <crawlerName> is not running", got "Crawler is not running.")'. The recorded message's fixed text is "Crawler with name "+" is not running"; the crawler name is the request's Name member.

Cause 4 - fixture glue-data-quality-ruleset-evaluation-run-cancel-and-recancel, step task#11, GetDataQualityRulesetEvaluationRun, status 200 expected / 200 actual: '$.AdditionalRunOptions.Engine: value_mismatch (expected GLUE, got SPARK)'. Cluster also covers ...#task#13 and glue-data-quality-ruleset-evaluation-run-scores-own-table#task#10.

## Steps to Reproduce
Replay the wire fixture corpus (trace set simparity-wire-aws-v1) against the emulator built from this checkout, then inspect these steps:
1. glue-cflog-get-tables-paginated-and-filtered step task#6 - GetTables with MaxResults set on a database holding several tables; compare the returned NextToken's form against the recorded token's shape.
2. glue-cflog-get-tables-paginated-and-filtered step task#7 - re-issue GetTables with that NextToken and the same MaxResults; the emulator returns more tables than MaxResults allows and omits NextToken although tables remain.
3. glue-crawler-stop-not-running step task#7 - StopCrawler on a crawler in the READY state; inspect the HTTP 400 CrawlerNotRunningException Message.
4. glue-data-quality-ruleset-evaluation-run-cancel-and-recancel step task#11 - StartDataQualityRulesetEvaluationRun then GetDataQualityRulesetEvaluationRun on the run id; inspect AdditionalRunOptions.Engine.

## Resolution

Causes 2, 3 and 4 are closed, each by the rule it is an instance of.

Cause 2: a paginated listing of this catalog pages the records its request SELECTS. The
`Expression` decides WHICH tables the listing holds ("only those tables whose names match the
pattern are returned"), `MaxResults` bounds how many of THOSE one response returns, and a
continuation token comes back exactly while the selection holds a table after the page - so a
table the pattern leaves out is passed over instead of taking a matching table's place, every
page but the last is full, and a walk that stops at the first page with no token has seen every
match once. `GetTables` was the one listing of this crate that cut its page from the UNFILTERED
list and applied the matcher to the page afterwards; it now selects before the page boundary, as
`GetPartitions` and `GetDatabases` already do. Pinned by `tests/all/get_tables_filtered_page_boundary.rs`
and the filtered rows of `tests/all/pagination_tokens.rs` and
`tests/all/get_tables_page_size_continuation.rs`.

Cause 3: already answered by the tree this fix was written against -
`crate::state::messages::crawler_not_running` interpolates the requested name into AWS's
wording, and `glue-crawler-stop-not-running` replays clean. Pinned by `tests/all/crawler_stop.rs`.

Cause 4: a data quality ruleset evaluation run reports the engine it RUNS ON, and a run started
without one of its own runs on the service's own managed Glue engine. The member is recorded
rather than modelled, so its value is not drawn from the `DataQualityEngine` value set that types
a different member on a different shape. Pinned by `tests/all/data_quality_ruleset_evaluation_runs.rs`.

Cause 1 is DECLINED: the `GetTables` continuation token is a value the service GENERATES per
run. It already carries the modelled type of its member (`Token`, a plain string with no length
or pattern) and every invariant a continuation token has - opaque, one token per position of one
listing however often it is read, unique, bound to the catalog and database it was minted for,
and refused when this store did not mint it. The replay compares it with one recorded run's
token, which no issued form reproduces: a plaintext cursor, a base64 cursor document, a long
hexadecimal rendering of the cursor, a base64 authenticated token and the opaque handle in place
today have each been replayed in earlier rounds and all diverge identically (recorded in
`20261209T190429Z-glue-mints-pagination-tokens-run-ids-graph-node.md`). The `$.TableList[*]` key
is filed on the same continuation step, whose only remaining difference is that token's value.
