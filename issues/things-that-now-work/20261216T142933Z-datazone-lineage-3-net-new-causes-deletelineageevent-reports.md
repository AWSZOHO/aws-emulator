Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted datazone.lineage-run-events-version-job-node-history datazone.query-graph-pages-upstream-jobs-after-write datazone.query-graph-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted|run#30|AssertionError|assert deleted["processingStatus"] in ("DELETE_PENDING", "DELETED"), (
Issue-Key: datazone.lineage-run-events-version-job-node-history|run#24|AssertionError|assert kinds == {"amazon.datazone.JobRunLineageNodeType"}, f"the job history lists types {kinds!r}"
Issue-Key: datazone.query-graph-pages-upstream-jobs-after-write|run#10|Timeout|page = dz.query_graph(domainIdentifier=domain_id, match=match, maxResults=1, **kwargs)
Issue-Key: datazone.query-graph-unissued-next-token-rejected|run#10|Timeout|for i in dz.query_graph(domainIdentifier=domain_id, match=match)["items"]}
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 6bc743e2757a0acf813966ea33be8506b1eeb305

# datazone lineage: 3 net-new causes — DeleteLineageEvent reports SUCCESS and leaves the graph standing, a job node's history lists the job instead of its runs, and QueryGraph only follows the newest version's edges

> _Note: this issue was identified against the code base at commit `6bc743e2757a0acf813966ea33be8506b1eeb305`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLineageEvent, ListLineageNodeHistory, QueryGraph

## Description
The DataZone data-lineage surface diverges from AWS in three independent places, all reached from behavioral checks of the lineage and lineage-graph groups. 3 net-new causes are bundled here; a fixer must close all three before submitting.

Related open issues (named for context — none of them carries these checks' replay keys, so none covers these failures): 20261209T121748Z-datazone-lineage-events-and-graph-queries-use-the.md (GetLineageEvent media type, read-after-delete 404, QueryGraph node projection/400), 20261211T040635Z-datazone-an-openlineage-run-event-wires-the-output.md (dataset wired to the JOB node instead of the RUN node), 20261214T110412Z-datazone-deletelineageevent-reports-processingstatus-success-instead-of-delete.md (the same DeleteLineageEvent status value, keyed on a WIRE fixture step, not on this behavioral check). The resolved issue 20261209T131755Z-datazone-lineage-graph-wires-datasets-to-job-nodes.md claimed to carry replay keys for the first two checks below; both still fail, on 200 responses with wrong values (not on a refusal), so they are filed here as live divergences rather than as a reopen.

Cause 1 of 3 — DeleteLineageEvent answers processingStatus SUCCESS instead of a delete-phase status, and leaves the nodes the event built standing.
AWS: Smithy DeleteLineageEvent — DELETE /v2/domains/{domainIdentifier}/lineage/events/{identifier}, success status 200, output { id: LineageEventIdentifier, domainId: DomainId, processingStatus: LineageEventProcessingStatus }. The modeled enum lists only REQUESTED | PROCESSING | SUCCESS | FAILED, so the delete-phase value is recorded behavior only: the recorded 200 answer to a delete carries a status that says the DELETION is in flight or done (DELETE_PENDING, then DELETED once the purge has run) — AWS enums are open, so a value outside the published list is expected on the wire. The recording then shows the event becoming unreadable: GetLineageEvent answers 404 ResourceNotFoundException with the fixed message "The given Lineage Event doesn't exist. Try creating Lineage Event before accessing it." (no variable parts), ListLineageEvents no longer lists it, and the lineage NODES that event's processing materialised go with it — ListLineageNodeHistory on the output dataset's sourceIdentifier answers 404 ResourceNotFoundException with the fixed message "The given LineageNode doesn't exist. Try creating LineageNode before accessing it." once the event that created the node is gone.
Emulator: answers 200 with processingStatus "SUCCESS" — the status the event already carried from its successful ingestion — so the delete response is indistinguishable from a read of a healthy, still-present event. The handler also removes only the event record and, by its own documented contract, deliberately keeps the lineage nodes its processing contributed, so the graph outlives the only event that built it. (The check stops at the status assertion, so the follow-on not-found assertions on GetLineageEvent/ListLineageEvents/ListLineageNodeHistory were not reached and are unverified; the handler's state write shows the node-teardown half is absent.)
Why: a client that polls processingStatus to learn whether a lineage event is being purged sees a terminal SUCCESS and concludes nothing was scheduled, so compliance/purge workflows report the wrong state; and an impact-analysis client still walks a graph whose source event no longer exists, so deleted lineage keeps being rendered.
Fix: the DeleteLineageEvent handler (services/service-com-amazonaws-datazone-datazone/src/ops/delete_lineage_event.rs, handle() around the DeleteLineageEventOutput construction) must report the delete-phase status rather than echoing the removed record's ingestion status, and its lineage state (services/service-com-amazonaws-datazone-datazone/src/state/lineage_nodes.rs) must drop the node versions that event contributed, dropping a node entirely when no event remains behind it.
Traces: datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted (AssertionError: DeleteLineageEvent answered 'SUCCESS').

Cause 2 of 3 — ListLineageNodeHistory on a JOB node lists that job node's own versions instead of one run node per posted run.
AWS: recorded behavior only (the model does not enumerate the managed lineage node types). ListLineageNodeHistory — GET /v2/domains/{domainIdentifier}/lineage/nodes/{identifier}/history, 200, output { nodes: LineageNodeSummaries, nextToken } where each LineageNodeSummary carries required id and typeName plus sourceIdentifier and eventTimestamp. For a JOB node (identifier "<job namespace>.<job name>") the history AWS serves is the job's RUNS: every row has typeName "amazon.datazone.JobRunLineageNodeType", the rows carry one eventTimestamp per posted run event, and the rows carry DISTINCT ids — one per run — never the job node's own id repeated.
Emulator: the handler resolves the addressed node and projects that node's stored version list through the node's own type, so a job node's history comes back as rows with typeName "amazon.datazone.JobLineageNodeType" all sharing the job node's id. After two run events the check reads types {'amazon.datazone.JobLineageNodeType'} where AWS gives {'amazon.datazone.JobRunLineageNodeType'}. HTTP status is 200 in both cases; no error code is involved.
Why: a client listing a job's history to enumerate its executions gets one entry per event all pointing at the same job node, so it cannot address an individual run, cannot GetLineageNode the run to see which inputs that execution read, and parsing built against the "<job>/<runId>" run identifier shape breaks on a bare job identifier.
Fix: the ListLineageNodeHistory handler / the history projection in the lineage node state (services/service-com-amazonaws-datazone-datazone/src/ops/list_lineage_node_history.rs and the version_summary projection in services/service-com-amazonaws-datazone-datazone/src/state/lineage_nodes.rs) — a job node's history must be its run nodes, each with its own node id, typeName amazon.datazone.JobRunLineageNodeType and the event timestamp of that run, not the job node re-reported once per version.
Traces: datazone.lineage-run-events-version-job-node-history (AssertionError: the job history lists types {'amazon.datazone.JobLineageNodeType'}).

Cause 3 of 3 — QueryGraph's LINEAGE/IN traversal from a dataset reports only the newest event's upstream job, so a dataset written by several jobs never shows them all and the query never settles.
AWS: recorded behavior only. QueryGraph — POST /v2/domains/{domainIdentifier}/graph/query, 200, input match = [ {entityPattern: {entityType: LINEAGE_NODE, identifier: "<namespace>/<dataset>"}}, {relationPattern: {relationType: LINEAGE, relationDirection: IN}} ], output { items: ResultItemList, nextToken }, maxResults @range 1..50, paginated (items/nextToken). A dataset node that N different jobs have written reports ALL N jobs upstream: items hold one lineageNode per job, each with typeName "amazon.datazone.JobLineageNodeType" and sourceIdentifier "<job namespace>.<job name>", each job listed exactly once across the whole paged walk, and each job's downstreamLineageNodeIds containing the dataset node's id. With maxResults=1 the answer is paged one job at a time and the last page carries no nextToken.
Emulator: the traversal follows only the edges of each node's LATEST version (state/graph_query.rs graph_traversal uses node.latest_version(), and a run reached is collapsed to its job via job_of_run). Each further run event about the same dataset adds a NEW version of that dataset node carrying only that run's edges, so an IN query from a dataset three jobs have written reaches just the job of the most recent event. The two checks poll QueryGraph for up to 120 s waiting for the full upstream set and never see it, so both exhaust the 60 s check budget: "Check timed out after 60.0s". Hypothesis: AWS's lineage relation is a property of the graph, not of one node version, so every job that ever wrote the dataset stays upstream of it; the emulator scopes the relation to a single version.
Why: impact analysis and lineage rendering silently lose producers — a dataset fed by several pipelines shows only whichever wrote last, and a client paging the answer sees a complete, token-terminated page set, so it has no signal that producers were dropped. The downstream pagination behaviour the second check exercises (a one-item page of two upstream jobs, the issued nextToken resuming after it, and a forged or altered token being refused ValidationException with the message "The token is malformed") is never reached and stays unverified.
Fix: the QueryGraph traversal in the lineage graph state (services/service-com-amazonaws-datazone-datazone/src/state/graph_query.rs, graph_traversal / relation_neighbors) must take a node's lineage relations from every version the node holds, not only latest_version(), de-duplicating the reached entities as it already does, so an IN query from a dataset reports every job that wrote it.
Traces: datazone.query-graph-pages-upstream-jobs-after-write, datazone.query-graph-unissued-next-token-rejected (both time out after 60.0 s in the loop that polls QueryGraph for the dataset's upstream jobs).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 65/89 passed; service datazone 65/75 (10 failed). The four failures below are the ones not marked ALREADY FILED or OWNED by the report.

Cause 1 — [mismatch] datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted
  check_datazone_lineage_complete_run_event_builds_dataset_graph_until_deleted.py line 196:
    assert deleted["processingStatus"] in ("DELETE_PENDING", "DELETED")
    AssertionError: DeleteLineageEvent answered 'SUCCESS'
  Everything before the delete matched AWS: PostLineageEvent returned the domain's id, the event reached processingStatus SUCCESS, GetLineageEvent returned the posted body byte for byte, ListLineageEvents summarised it as the COMPLETE run, and the dataset -> job run -> dataset walk resolved. Only the delete answer and the teardown diverge.
  Handler: services/service-com-amazonaws-datazone-datazone/src/ops/delete_lineage_event.rs lines 200-206 build the output from the removed record (`processing_status: Some(removed.processing_status)`); lines 14-17 of its module doc state the contract that the lineage NODES the event's processing contributed are deliberately kept.
  Model: DeleteLineageEvent output = { id, domainId, processingStatus }; enum LineageEventProcessingStatus = REQUESTED | PROCESSING | SUCCESS | FAILED (the delete-phase value is recorded-only; AWS enums are open).

Cause 2 — [mismatch] datazone.lineage-run-events-version-job-node-history
  check_datazone_lineage_run_events_version_job_node_history.py line 398:
    assert kinds == {"amazon.datazone.JobRunLineageNodeType"}
    AssertionError: the job history lists types {'amazon.datazone.JobLineageNodeType'}
  The check posted two COMPLETE run events for one job at two distinct eventTimestamps, read the job node by its sourceIdentifier "<jobs namespace>.<job>", then paged ListLineageNodeHistory on that node's id. The two posted timestamps and the job name are per-run values generated by the check; the requirement is that the history rows are the job's RUN nodes (distinct ids, typeName amazon.datazone.JobRunLineageNodeType, one eventTimestamp per posted event).
  Handler: services/service-com-amazonaws-datazone-datazone/src/ops/list_lineage_node_history.rs lines 336-340 project `node.version_summary(version)` for each stored version of the addressed node, i.e. the node's own type and id.
  Model: ListLineageNodeHistory GET /v2/domains/{domainIdentifier}/lineage/nodes/{identifier}/history -> 200 { nodes: LineageNodeSummaries, nextToken }; LineageNodeSummary requires id and typeName and carries sourceIdentifier and eventTimestamp.

Cause 3 — [mismatch] datazone.query-graph-pages-upstream-jobs-after-write and [mismatch] datazone.query-graph-unissued-next-token-rejected
  Both: "Error: Check timed out after 60.0s".
  Both checks create a domain, post one COMPLETE run event per job (three jobs 'ingest'/'cleanse'/'aggregate' in the first, two jobs 'extract'/'enrich' in the second) with every job writing the same output dataset "<namespace>/dst", wait for each event to reach processingStatus SUCCESS, then poll QueryGraph(match=[{entityPattern:{entityType:LINEAGE_NODE, identifier:"<namespace>/dst"}}, {relationPattern:{relationType:LINEAGE, relationDirection:IN}}]) for up to 120 s until the set of returned lineageNode.sourceIdentifier equals every job that wrote the dataset. The set never arrives, so the 60 s check budget expires inside that loop; the job names and namespace are per-run values, the requirement is that every job that wrote the dataset is reported.
  State: services/service-com-amazonaws-datazone-datazone/src/state/graph_query.rs graph_traversal (lines 97-133) walks only `node.latest_version()` edges; services/service-com-amazonaws-datazone-datazone/src/state/lineage_nodes.rs lines 21-29 document that each later event about the same thing adds another VERSION of the node, so each new run event's edges replace the previous run's on the latest version the traversal reads.
  Model: QueryGraph POST /v2/domains/{domainIdentifier}/graph/query -> 200 { items, nextToken }, match length exactly 2, maxResults @range 1..50, paginated items/nextToken.

## Steps to Reproduce
Cause 1:
1. CreateDomain with a DataZone-assumable execution role; wait for GetDomain status AVAILABLE.
2. PostLineageEvent with an OpenLineage COMPLETE run event (job {namespace, name}, run {runId}, one input and one output dataset); poll GetLineageEvent until processingStatus is SUCCESS.
3. DeleteLineageEvent(domainIdentifier=<domain>, identifier=<eventId>) and read processingStatus from the 200 body: the emulator answers "SUCCESS"; AWS answers the delete-phase status (DELETE_PENDING).
4. Then poll GetLineageEvent until it 404s with "The given Lineage Event doesn't exist. Try creating Lineage Event before accessing it.", check ListLineageEvents no longer lists the id, and call ListLineageNodeHistory on "<outputNamespace>/<outputName>" — AWS 404s it with "The given LineageNode doesn't exist. Try creating LineageNode before accessing it." once its only event is gone.
5. Replay check datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted.

Cause 2:
1. In a fresh AVAILABLE domain, PostLineageEvent twice for the SAME job (same job namespace and name) with two different run.runId values and two different eventTime values; wait for both to reach processingStatus SUCCESS.
2. GetLineageNode(identifier="<job namespace>.<job name>") to get the job node's id.
3. Page ListLineageNodeHistory(identifier=<job node id>) and collect typeName/id/eventTimestamp of every row.
   Observed: both rows typeName "amazon.datazone.JobLineageNodeType", both carrying the job node's own id.
   Expected: one row per posted run, typeName "amazon.datazone.JobRunLineageNodeType", with two distinct node ids and the two posted event timestamps.
4. Replay check datazone.lineage-run-events-version-job-node-history.

Cause 3:
1. In a fresh AVAILABLE domain, PostLineageEvent once per job for two or three DIFFERENT jobs in the same namespace, each event writing the same output dataset {namespace, name: "dst"}; wait for each event to reach processingStatus SUCCESS.
2. QueryGraph(domainIdentifier=<domain>, match=[{entityPattern:{entityType:"LINEAGE_NODE", identifier:"<namespace>/dst"}}, {relationPattern:{relationType:"LINEAGE", relationDirection:"IN"}}]).
   Observed: only the job of the most recently posted event is reported.
   Expected: one item per job that wrote the dataset, each typeName "amazon.datazone.JobLineageNodeType", sourceIdentifier "<namespace>.<job>", each listing the dst node id in downstreamLineageNodeIds.
3. Repeat with maxResults=1 and follow nextToken: AWS pages one job at a time, each job exactly once, with no nextToken on the last page; a forged or altered token is refused ValidationException "The token is malformed" while the issued token keeps working.
4. Replay checks datazone.query-graph-pages-upstream-jobs-after-write and datazone.query-graph-unissued-next-token-rejected.
