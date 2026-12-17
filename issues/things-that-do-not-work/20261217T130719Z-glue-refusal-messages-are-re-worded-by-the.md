Issue-Source: trace-sweep-divergence
Issue-Trace: glue-crawler-start-stop-and-crawl-history
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-crawler-start-stop-and-crawl-history glue-tag-resource-tags-to-add-entry-bounds glue-system-logs-for-session-and-job-run-not-found schema-versions-delete-versions-length-edge test-connection-broker-scopes-count-bound glue-resource-policy-arn-length-edge glue-batch-delete-connection-list-and-catalog-id-edges glue-cancel-recommendation-run-run-id-character-set
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StartCrawler|4xx->4xx|$.Message
Issue-Key: glue|StopCrawler|4xx->4xx|$.Message
Issue-Key: glue|GetSystemLogsForJobRun|4xx->4xx|$.Message
Issue-Key: glue|DeleteSchemaVersions|4xx->4xx|$.Message
Issue-Key: glue|TestConnection|4xx->4xx|$.Message
Issue-Key: glue|TestConnection|4xx->4xx|$.__type
Issue-Key: glue|GetResourcePolicy|4xx->4xx|$.Message
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-94ff1cdf-25.ErrorMessage
Issue-Key: glue|CancelDataQualityRuleRecommendationRun|4xx->4xx|$.Message
Issue-Key: glue|CancelDataQualityRuleRecommendationRun|4xx->4xx|$.__type
Issue-Related: 20261217T130719Z-glue-enum-and-length-refusals-answer-an-unmodeled.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue refusal messages are re-worded by the emulator across crawler, tag and connection paths

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
10 causes, one shared fault: the refusal text is authored by the emulator instead of reproducing Glue's wording. AWS's error message for a given error class is a requirement - its fixed text verbatim, with only names, ids and limits taken from the request or state. Each cause below shows the emulator substituting its own sentence (usually a request-derived narrative) for AWS's.

Cause 1 of 10: StartCrawler on a running crawler. AWS: HTTP 400 CrawlerRunningException, `Message` = `Crawler is already running.` - wholly fixed text, no request values. Emulator: `Crawler with name <name> has already started`. Why: a client matching the documented sentence does not recognise the state, and the emulator leaks the crawler name into a message AWS keeps constant. Fix: the StartCrawler handler's refusal text. Traces: glue-crawler-start-stop-and-crawl-history#task#9.

Cause 2 of 10: StopCrawler on an idle crawler. AWS: `Crawler is not running.` (fixed). Emulator: `Crawler with name <name> is not running`. Traces: glue-crawler-start-stop-and-crawl-history#task#12.

Cause 3 of 10: TagResource past the 50-tag ceiling. AWS: `Too many Tags` (fixed). Emulator: `TagsToAdd would leave the resource holding 51 tags, more than the 50 allowed per resource`. Traces: glue-tag-resource-tags-to-add-entry-bounds#task#7.

Cause 4 of 10: GetSystemLogsForJobRun for an unknown run id. AWS: `Job run id not found` (fixed). Emulator: `Job run not found for the given job name and runId.`. Traces: glue-system-logs-for-session-and-job-run-not-found#task#2.

Cause 5 of 10: DeleteSchemaVersions with a malformed Versions range. AWS: `Invalid Number. Parameter Name: Versions` (fixed text, parameter name from the request). Emulator: `The parameter value contains one or more characters that are not valid. Parameter Name: Versions` - a different error sentence altogether. Traces: schema-versions-delete-versions-length-edge#task#1 (also #task#2).

Cause 6 of 10: TestConnection against an unsupported connection type. AWS: HTTP 400 InvalidInputException, `TestConnection is not supported for the ConnectionType: <type>` - fixed text with the requested type appended. Emulator: ValidationException with `TestConnection is only supported for the Unified Connections`, so both the error class and the sentence are wrong and the type is not named. Traces: test-connection-broker-scopes-count-bound#task#1 (also #task#2).

Cause 7 of 10: GetResourcePolicy with a malformed ResourceArn. AWS: `Invalid resource arn provided.` (fixed). Emulator: `ResourceArn must be the ARN of a Glue resource of this account and Region; got "<arn>"`, echoing the whole request value. Traces: glue-resource-policy-arn-length-edge#task#2.

Cause 8 of 10: BatchDeleteConnection per-entry errors. AWS: each `Errors.<name>.ErrorMessage` = `Connection not found <name>` - fixed prefix plus the requested connection name. Emulator: `Connection with name <name> in account <accountId> is not found`, which also leaks the account id. Status is 200 on both sides, so this is a body-only divergence a client parses per entry. Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2.

Cause 9 of 10: CancelDataQualityRuleRecommendationRun with a tab in the run id. AWS: HTTP 400 EntityNotFoundException, `Cannot find Data Quality Run in account <accountId> with id <runId>` - fixed text with the account id and the requested run id. Emulator: InvalidInputException with `Invalid RunId: must start with 'dqrun-'`, so both the error class and the sentence are the emulator's own. Traces: glue-cancel-recommendation-run-run-id-character-set#task#1.

Cause 10 of 10: the same operation with a run id that fails the modelled pattern. AWS: ValidationException; emulator: InvalidInputException. Traces: glue-cancel-recommendation-run-run-id-character-set#task#2.

The open issues 20261030T000205Z-glue-delete-path-refusals-carry-emulator-authored-messages.md and 20261209T190429Z-glue-schema-registry-refusals-carry-emulator-authored-messages.md cover the same class of defect on other operations and do not carry these replay keys.

## Evidence
Expected vs actual, per cause: `Crawler is already running.` vs `Crawler with name <name> has already started`; `Crawler is not running.` vs `Crawler with name <name> is not running`; `Too many Tags` vs `TagsToAdd would leave the resource holding 51 tags, more than the 50 allowed per resource`; `Job run id not found` vs `Job run not found for the given job name and runId.`; `Invalid Number. Parameter Name: Versions` vs `The parameter value contains one or more characters that are not valid. Parameter Name: Versions`; InvalidInputException `TestConnection is not supported for the ConnectionType: JDBC` vs ValidationException `TestConnection is only supported for the Unified Connections`; `Invalid resource arn provided.` vs `ResourceArn must be the ARN of a Glue resource of this account and Region; got "<arn>"`; `Connection not found <name>` vs `Connection with name <name> in account <accountId> is not found`; EntityNotFoundException `Cannot find Data Quality Run in account <accountId> with id <runId>` vs InvalidInputException `Invalid RunId: must start with 'dqrun-'`; ValidationException vs InvalidInputException.
In each expected message the quoted sentence is fixed text; only names, ids and the stated limit come from the request or state.

## Steps to Reproduce
Replay glue-crawler-start-stop-and-crawl-history step task#9 and each listed fixture#step, then compare the error `__type` and the message member against the recorded response.
