Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__opensearch.obs-opensearch-3-index-slow-and-application-logs-publish-to-their-own-log-groups logs__opensearch.opensearch-search-slow-logs-reach-the-log-group-only-for-an-index-over-threshold
Issue-Key: logs__opensearch.obs-opensearch-3-index-slow-and-application-logs-publish-to-their-own-log-groups|run#52|Timeout|time.sleep(2)
Issue-Key: logs__opensearch.opensearch-search-slow-logs-reach-the-log-group-only-for-an-index-over-threshold|run#43|Timeout|time.sleep(2)
Issue-Related: 20261209T222957Z-logs-opensearch-opensearch-log-publishing-still-delivers-nothing.md
Issue-Related: 20261206T090528Z-logs-opensearch-opensearch-service-slow-log-application-log.md
Issue-Related: 20261210T235017Z-logs-opensearch-a-domain-s-published-endpoint-host.md
Issue-Commit: 9eab0904d

# logs__opensearch: both slow-log delivery checks still reach no verdict — one of their waits never settles, and the replay reports no divergence to place it on

> _Note: this cause was identified against the code base at commit `9eab0904d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was the residual half of `20261209T222957Z-logs-opensearch-opensearch-log-publishing-still-delivers-nothing.md`. The divergence that report records for the DELIVERED LINE — "the INDEX_SLOW_LOGS group receives a message naming the over-threshold index and carrying a `took` clause plus the written document's marker term from its source[...] clause" — is fixed (a domain now delivers the engine's own log line rather than a JSON document, `services/service-com-amazonaws-opensearch-amazonopensearchservice/src/state/log_publishing.rs`), and that report now sits under `issues/things-that-now-work/`; the checks still reach no verdict, so this cause is unfixed and is re-filed here with its two `Issue-Key`s so it is not recorded as working._

## Operation
UpdateDomainConfig (and the waits the two checks open between its legs)

## Description
Cause 1 of 1: both slow-log delivery checks are still killed at their wall-clock budget — `Error: Check timed out after 60.0s` — with no status, error code or delivered message compared, so neither grades a single leg. The replay places the failure on a `time.sleep(2)` of a poll loop (`run#52` for the index/application check, `run#43` for the search check), which is AFTER the line each check builds its data-plane base on (`run#26` and `run#22` in the run recorded by `20261210T235017Z`), so one of the waits between that line and the terminal consumer read never settles. The replay reports no divergence of any call, so nothing in it names WHICH wait.

What has been driven end to end against this checkout, in process and over a real connection to the address `DescribeDomain` publishes, with every step answering as the resolved report's Expected section describes it — so a fixer need not re-walk it:

* the two destination groups created and granted through CloudWatch Logs' own `CreateLogGroup` and `PutResourcePolicy` (`resourceArn` naming the group, the grant on `<group arn>:*` for `es.amazonaws.com`);
* `CreateDomain` with the single-node `t3.small.search` / `gp3` topology and an access policy naming the account root, then the settle a client polls for — `Processing` false, `DomainProcessingStatus` `Active`, an `Endpoint` published;
* `DescribeDomainConfig` reporting the log-publishing container with its own `OptionStatus`, `Active` once the domain has settled, whether the create enabled a log type or not (`tests/all/zz_diagnostic_create_option_status.rs`);
* `UpdateDomainConfig` naming a log-group ARN no group backs: refused synchronously `400 ValidationException`, with no enabled option and no occurrence of that ARN on the domain afterwards, and the NEXT `UpdateDomainConfig` accepted (the refusal opens no configuration change);
* the publishing-enable `UpdateDomainConfig` for two real groups: accepted, the domain settles back with each log type echoed under its own `LogType` with `Enabled` true, and the option's own state `Active`;
* `GET /` answering the cluster banner at the published address and at the prefixed path-style address, signed with the credential a client of a started emulator holds, on a domain whose access policy names the account root (`tests/all/zz_diagnostic_prefixed_root.rs`);
* two indexes created, `index.indexing.slowlog.threshold.index.warn` / `index.search.slowlog.threshold.query.warn` written on ONE of them through the index-settings API (`0ms`) and the twin left at the engine's documented default (`-1`), a document carrying a marker written into each and each searched;
* `logs:FilterLogEvents` on the INDEX_SLOW_LOGS group reporting a line naming the over-threshold index with its `took[…]` clause and the marker inside `source[…]`, nothing naming the twin, and no slow-log line in the ES_APPLICATION_LOGS group (`tests/all/log_publishing_a_client_turns_on.rs`, and the router suite `core/router/tests/all/opensearch_log_publishing_turned_on_by_an_update.rs`, which dials the published socket over a real TLS connection).

So the wait that does not settle is not one of those conditions as this emulator answers them. What is left to find is the condition the two checks actually poll between the base they build and the group they read — the index/application check reaches its sleep at `run#52` and the search check at `run#43`, and the sibling checks that dial the same published endpoint and read the same groups (logs__opensearch.osdocstat-audit-log-records-document-get-without-response-status, logs__opensearch.e2e-osdocstat-document-request-status-logs-lifecycle) do reach their verdicts, so the gap is in a leg those two do not share: enabling publishing on a live domain, the index-level slow-log thresholds, or the twin-index differential.

Why: a client that turns on OpenSearch slow-log publishing to diagnose a slow index sees no verdict from either check, so the per-LogType isolation, the threshold rule and the synchronous refusal of a mistyped log-group ARN all remain unobservable in the corpus even though each answers correctly when driven directly.

Fix: find the wait. The most direct route is to instrument the replay rather than the emulator: run the two checks against a booted emulator and record which request they repeat until the budget ends, then make that condition settle. Both checks must be re-replayed to confirm.

## Evidence
Replay of both units against this checkout, after the delivered-line fix:

```
logs__opensearch.obs-opensearch-3-index-slow-and-application-logs-publish-to-their-own-log-groups — Check timed out after 60.0s
logs__opensearch.opensearch-search-slow-logs-reach-the-log-group-only-for-an-index-over-threshold — Check timed out after 60.0s
```

`expected` is empty for both: no call diverged, so the verdict carries nothing to place the failure on beyond the `time.sleep(2)` each check was killed inside. The per-run ports, domain names and group names in either run are per-run values; the requirement is that each check's waits settle so its legs are graded.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. `logs.CreateLogGroup` two groups and, for each, `logs.PutResourcePolicy` granting `es.amazonaws.com` `logs:CreateLogStream` and `logs:PutLogEvents` on `<group arn>:*`.
3. `opensearch.CreateDomain` with the single-node `t3.small.search` / `gp3` topology, `EngineVersion OpenSearch_2.11` and no log publishing; poll `DescribeDomain` until `Processing` is false with an `Endpoint`.
4. `opensearch.UpdateDomainConfig` with `LogPublishingOptions={'INDEX_SLOW_LOGS': {CloudWatchLogsLogGroupArn: <ARN of a group nobody created>, Enabled: true}}` — refused `400 ValidationException` — then the same call naming the two real groups; poll until the domain settles and the option's state is `Active`.
5. On the published endpoint, `PUT` two indexes, write `index.indexing.slowlog.threshold.index.warn='0ms'` on one through `PUT /<index>/_settings`, and `PUT` one document carrying a unique marker into each.
6. Poll `logs.FilterLogEvents` on the INDEX_SLOW_LOGS group for a line naming the over-threshold index with `took[` and the marker. Every step above answers; replay `logs__opensearch.obs-opensearch-3-index-slow-and-application-logs-publish-to-their-own-log-groups` and `logs__opensearch.opensearch-search-slow-logs-reach-the-log-group-only-for-an-index-over-threshold` and both are still killed at 60 s, so the wait to find is one the steps above do not reproduce.
