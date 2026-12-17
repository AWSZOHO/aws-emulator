Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-tsd-next-token-reused-across-databases glue-get-databases-page-size-and-catalog-id-length-edges data-quality-run-ruleset-name-length-bound glue-schema-name-and-description-pattern-edges glue-data-quality-statistic-annotation-and-batch-run-reads glue-publish-data-quality-result-v2-input-rejections
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetTables|2xx->2xx|$.NextToken
Issue-Key: glue|GetTables|2xx->2xx|$.TableList[*]
Issue-Key: glue|GetDatabases|2xx->2xx|$.DatabaseList[*]
Issue-Key: glue|GetDataQualityResult|2xx->2xx|$.RuleResults[*].EvaluatedMetrics
Issue-Key: glue|GetSchema|2xx->2xx|$.Description
Issue-Key: glue|BatchPutDataQualityStatisticAnnotation|2xx->4xx|$.FailedInclusionAnnotations
Issue-Key: glue|BatchPutDataQualityStatisticAnnotation|2xx->4xx|status
Issue-Key: glue|PublishDataQualityResultV2|2xx->2xx|$.ResultId
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue read paths omit recorded response fields and mis-page results

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
7 causes, one shared fault family: Glue read and write-ack bodies are assembled from the emulator's own state rather than reproducing the recorded response, so fields are dropped, pages are cut at the wrong place and issued identifiers take a form AWS does not issue.

Cause 1 of 7: GetTables pages at the wrong boundary. AWS: with the recorded MaxResults the page carries one table and a `NextToken`. Emulator: HTTP 200 with two tables (`TableList[1]` is an extra entry) and no `NextToken`, so the caller believes the listing is complete. Why: a paginating client silently loses or duplicates results depending on which side it trusts. Fix: the GetTables pagination in the handler/state layer. Traces: glue-cflog-get-tables-paginated-and-filtered#task#7.

Cause 2 of 7: GetTables issues a `NextToken` whose form does not match the one AWS issues for this call (the recording pins the token's shape, not its bytes; the emulator returns a bare 32-hex string). Why: a client that validates or round-trips the token against the recorded form rejects it. Traces: glue-cflog-get-tables-paginated-and-filtered#task#6 (also glue-tsd-next-token-reused-across-databases#task#8).

Cause 3 of 7: GetDatabases returns the wrong database. AWS: `DatabaseList[0]` is the database created in the fixture, with `CatalogId` and an empty `CreateTableDefaultPermissions`. Emulator: `DatabaseList[0]` is `default`, carrying `CatalogIdentifier` and `DatabaseId` members the recording does not have and omitting `CreateTableDefaultPermissions`. Why: a catalog-scoped list returns a different resource set than AWS. Fix: GetDatabases' catalog scoping and its serializer. Traces: glue-get-databases-page-size-and-catalog-id-length-edges#task#3.

Cause 4 of 7: GetDataQualityResult omits `EvaluatedMetrics`. AWS: each rule result carries `EvaluatedMetrics`, a map of the metrics the rule evaluated (e.g. a column's Minimum/Maximum). Emulator: `RuleResults[2].EvaluatedMetrics` is absent. Why: the metric values are the point of a data-quality result; a consumer reading them gets nothing. Fix: the data-quality rule evaluator / the GetDataQualityResult serializer. Traces: data-quality-run-ruleset-name-length-bound#task#12.

Cause 5 of 7: GetSchema returns a stale Description. AWS: `Description` is the value last written (the recording's multi-line description). Emulator: returns the earlier value. Why: a read-after-write on a schema description does not observe the write. Fix: CreateSchema/UpdateSchema description persistence. Traces: glue-schema-name-and-description-pattern-edges#task#5.

Cause 6 of 7: BatchPutDataQualityStatisticAnnotation refuses instead of reporting a per-entry failure. AWS: HTTP 200 with `FailedInclusionAnnotations` listing the rejected entry - `ProfileId`, `StatisticId` and `FailureReason` = `<profileId> is not a valid profileId` (fixed suffix, id from the request). Emulator: HTTP 400 with `FailedInclusionAnnotations` absent. Why: a batch API that reports partial failure in its body is turned into an all-or-nothing error, so the caller cannot tell which entries were accepted. Fix: the BatchPutDataQualityStatisticAnnotation handler must validate per entry and return 200. Traces: glue-data-quality-statistic-annotation-and-batch-run-reads#task#1.

Cause 7 of 7: PublishDataQualityResultV2 issues a `ResultId` in a form AWS does not issue (the recording pins the issued form; the emulator returns `dqresult-` followed by 32 hex characters). Why: a client that parses or validates the identifier rejects it. Fix: the data-quality result id allocator. The open issue 20261216T053331Z-glue-identifier-allocators-startdataqualityrulesetevaluationrun-runid-and-getworkflow-graph.md covers the same allocator family for other identifiers and does not carry this replay key. Traces: glue-publish-data-quality-result-v2-input-rejections#task#5.

## Evidence
Cause 1 - expected one `TableList` entry plus `NextToken`; actual two entries, `NextToken` missing (200 both sides).
Cause 2 - expected a `NextToken` of the recorded issued form; actual `a8f149153d4c4a8defe61aa606455b35`-style bare hex.
Cause 3 - expected `DatabaseList[0]` = the fixture's database with `CreateTableDefaultPermissions: []`; actual `default` with extra `CatalogIdentifier`/`DatabaseId`.
Cause 4 - expected `RuleResults[2].EvaluatedMetrics` present; actual missing.
Cause 5 - expected the newly written multi-line `Description`; actual the previous value.
Cause 6 - expected HTTP 200 with `FailedInclusionAnnotations` = [{ProfileId, StatisticId, FailureReason `<profileId> is not a valid profileId`}]; actual HTTP 400 with the member absent.
Cause 7 - expected a `ResultId` of the recorded issued form; actual `dqresult-` + 32 hex characters.

## Steps to Reproduce
Replay glue-cflog-get-tables-paginated-and-filtered step task#7 and each listed fixture#step, comparing status and the named response members against the recording.
