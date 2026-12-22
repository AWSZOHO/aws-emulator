Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.domain-create-and-delete-lifecycle datazone.post-lineage-event-to-deleted-domain-rejected datazone.query-graph-pages-upstream-jobs-after-write datazone.query-graph-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.domain-create-and-delete-lifecycle|_error#15|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: datazone.post-lineage-event-to-deleted-domain-rejected|run#8|AssertionError|assert got == ("AccessDeniedException", _DENIED), f"posting to the deleted domain gave {got!r}"
Issue-Key: datazone.query-graph-pages-upstream-jobs-after-write|run#10|Timeout|time.sleep(2)
Issue-Key: datazone.query-graph-unissued-next-token-rejected|run#10|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: df609b4a268c5911148658d574c104b1d27978d9

# datazone: 3 net-new causes — a DELETED domain still authorizes domain-scoped calls (repeat DeleteDomain answers 202, PostLineageEvent 404s instead of denying), and QueryGraph follows only a node's latest version so a dataset's upstream jobs are lost

> _Note: this issue was identified against the code base at commit `df609b4a268c5911148658d574c104b1d27978d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDomain, PostLineageEvent, QueryGraph

## Description
Three independent DataZone divergences, all reached from behavioral checks that the replay report did NOT mark ALREADY FILED or OWNED. 3 net-new causes are bundled here; a fixer must close all three before submitting.

Related open issues, named for context only — none of them carries these checks' replay keys, so none covers these failures: 20261216T142933Z-datazone-lineage-3-net-new-causes-deletelineageevent-reports.md (describes the same latest_version() traversal defect as Cause 3, but the report did not mark these two query-graph checks as OWNED by it, so they are filed here as live divergences), 20261209T121748Z-datazone-lineage-events-and-graph-queries-use-the.md (GetLineageEvent media type, QueryGraph node projection), 20261213T202615Z-datazone-domain-portalurl-and-validationexception-message-text-do.md (domain response text).

Cause 1 of 3 — DeleteDomain on a domain that is already DELETED is accepted again (202) instead of being refused.
AWS: Smithy DeleteDomain — DELETE /v2/domains/{identifier}, success status 202, output { status: DomainStatus (AVAILABLE|CREATING|CREATION_FAILED|DELETED|DELETING|DELETION_FAILED) }, modeled errors AccessDeniedException (403), ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ThrottlingException (429), ValidationException (400). Recorded behavior: once a domain's delete has driven it out of AVAILABLE, a SECOND DeleteDomain on the same identifier is REFUSED — either 404 ResourceNotFoundException, or 403 AccessDeniedException whose `message` member is the EMPTY string (a domain-scope denial carries no text at all, no fixed words and no variable parts). It is never answered as another success; `clientToken` idempotency covers a retry of an in-flight delete, not a delete of a domain the account no longer holds.
Emulator: the second DeleteDomain returns HTTP 202 with body {"status": "DELETED"} — indistinguishable from the first call's answer. The handler's own module doc states this contract ("a repeat of a delete the domain already carries is recognised by the domain's own DELETED status and answers the same"), and the state predicate it gates on counts a DELETED record as in scope.
Why: a client cannot tell "I deleted it" from "it is already gone" — a delete-then-verify or a reconciler that treats a 202 as proof the resource still existed will loop or report a resource it just removed as still present, and tests that assert the not-found/denied answer for a second delete pass against AWS and fail against the emulator.
Fix: the DeleteDomain handler's authorization/existence gate (services/service-com-amazonaws-datazone-datazone/src/ops/delete_domain.rs handle(), the authorizes_domain check at lines 191-198 and the status-repeat branch at lines 216-220) together with the store predicate ComAmazonawsDatazoneDatazoneState::authorizes_domain (services/service-com-amazonaws-datazone-datazone/src/state.rs lines 3820-3822, which is `self.domains.contains_key(id)` and deliberately ignores status): a domain already in DELETED status must be out of scope for a repeat delete, so the call is refused rather than answered with the terminal status again.
Traces: datazone.domain-create-and-delete-lifecycle.

Cause 2 of 3 — PostLineageEvent to a DELETED domain answers 404 ResourceNotFoundException instead of the 403 denial AWS gives.
AWS: Smithy PostLineageEvent — POST /v2/domains/{domainIdentifier}/lineage/events, success 200, errors AccessDeniedException (403), ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ServiceQuotaExceededException (402), ThrottlingException (429), ValidationException (400). Recorded behavior: posting the same OpenLineage run event to a domain that has since been deleted is refused with 403 AccessDeniedException and the message "User is not permitted to perform operation: PostLineageEvent" — fixed text plus ONE variable part, the operation name of the request (nothing from the path, body or store appears in it). DataZone answers a gone domain as a permission the caller does not hold, not as an existence report.
Emulator: answers 404 ResourceNotFoundException with message "Domain <domainIdentifier> not found" (observed: "Domain dzd_0mxtkoavc00001 not found"; the id is a per-run value, the defect is the status/code/wording class). The handler already builds the correct denial — state::not_permitted_message(Self::NAME) — but only on the authorizes_domain branch, and authorizes_domain returns true for a stored DELETED record, so the request falls through to the live_domain() miss branch and is reported as a not-found instead.
Why: clients branch on the error class. A lineage producer that retries on ResourceNotFoundException (treating it as "the domain has not propagated yet") will retry forever against a deleted domain, and an authorization-aware client that logs/escalates AccessDeniedException never sees the access signal; the emulator also leaks that the identifier once named a domain, which the AWS denial deliberately does not.
Fix: the domain-scope predicate shared by the domain-scoped handlers — ComAmazonawsDatazoneDatazoneState::authorizes_domain (services/service-com-amazonaws-datazone-datazone/src/state.rs lines 3807-3822; its doc explicitly rules the DELETED status out of the authorization question) versus live_domain (lines 3824-3829, which does exclude it) — must agree that a deleted domain is one the caller holds nothing on, so PostLineageEvent (services/service-com-amazonaws-datazone-datazone/src/ops/post_lineage_event.rs handle(), lines 179-197) takes the denial branch rather than the not-found branch.
Traces: datazone.post-lineage-event-to-deleted-domain-rejected.

Cause 3 of 3 — QueryGraph's LINEAGE/IN traversal reports only the newest event's upstream job, so a dataset written by several jobs never reports them all and the query never settles.
AWS: Smithy QueryGraph — POST /v2/domains/{domainIdentifier}/graph/query, success 200, input match @length exactly 2, maxResults @range 1..50, nextToken @length 1..8192, output { items: ResultItemList, nextToken }, @paginated (inputToken nextToken / outputToken nextToken / pageSize maxResults / items items); errors AccessDeniedException 403, UnauthorizedException 401, ValidationException 400, ThrottlingException 429, InternalServerException 500. The traversal semantics are recorded behavior only: a dataset node that N different jobs have written reports ALL N jobs upstream for match=[{entityPattern:{entityType:LINEAGE_NODE, identifier:"<namespace>/<dataset>"}},{relationPattern:{relationType:LINEAGE, relationDirection:IN}}] — one item per job, each typeName "amazon.datazone.JobLineageNodeType", sourceIdentifier "<job namespace>.<job name>", each job exactly once across the whole paged walk, each job's downstreamLineageNodeIds containing the dataset node's id; with maxResults=1 the answer pages one job at a time and the last page carries no nextToken, a token the service issued resumes after the page it ended, and a forged or altered token is refused 400 ValidationException with the fixed message "The token is malformed" (no variable parts).
Emulator: the traversal walks only each node's LATEST version — services/service-com-amazonaws-datazone-datazone/src/state/graph_query.rs graph_traversal() lines 97-133 call node.latest_version() and take the neighbours from that one version (relation_neighbors, lines 140-146), and the module doc states the rule outright ("A node's edges are the ones its LATEST version states"). Each further run event about the same dataset adds a NEW version of that dataset node carrying only that run's edges, so an IN query from a dataset three jobs have written reaches just the job of the most recently posted event. Both checks poll QueryGraph for up to 120 s waiting for the full upstream set, never see it, and so burn the 60 s check budget: "Check timed out after 60.0s". Hypothesis: in AWS the lineage relation is a property of the graph rather than of one node version, so every job that ever wrote the dataset stays upstream of it.
Why: impact analysis and lineage rendering silently lose producers — a dataset fed by several pipelines shows only whichever wrote last, and because the answer is a complete, token-terminated page set the client gets no signal that producers were dropped. The pagination and token-rejection behaviour the second check exercises (one-item page, resumable issued token, ValidationException "The token is malformed" for a forged or altered token) is never reached and stays unverified.
Fix: the lineage graph traversal in state (services/service-com-amazonaws-datazone-datazone/src/state/graph_query.rs, graph_traversal / relation_neighbors) must take a node's lineage relations from EVERY version the node holds, not only latest_version(), de-duplicating reached entities as it already does, so an IN query from a dataset reports every job that wrote it.
Traces: datazone.query-graph-pages-upstream-jobs-after-write, datazone.query-graph-unissued-next-token-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 70/121 passed (57.9%); service datazone 70/101 (69%), 31 failed. The four failures below are the only datazone failures the report marked neither "ALREADY FILED" nor "OWNED by".

Cause 1 — [mismatch] datazone.domain-create-and-delete-lifecycle
  check_datazone_domain_create_and_delete_lifecycle.py line 53, in run -> line 161, in _error:
    redelete_code, redelete_message = _error(lambda: dz.delete_domain(identifier=domain_id, skipDeletionCheck=True))
    AssertionError: expected the call to be rejected, but it SUCCEEDED and returned
      {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'status': 'DELETED'}
  Everything before the re-delete matched: CreateDomain -> GetDomain AVAILABLE with a non-empty arn and rootDomainUnitId, DeleteDomain -> status DELETED. Only the SECOND delete diverges: expected ResourceNotFoundException, or AccessDeniedException with an empty message; got HTTP 202 {"status": "DELETED"}.
  Handler: services/service-com-amazonaws-datazone-datazone/src/ops/delete_domain.rs lines 185-220 (authorizes_domain gate, then the `if domain.status != DOMAIN_STATUS_DELETED` repeat branch); module doc lines 13-18 declare the repeat-answers-the-same contract.
  State: services/service-com-amazonaws-datazone-datazone/src/state.rs lines 3807-3822 — authorizes_domain is `self.domains.contains_key(domain_identifier)` and its doc states "The status of a domain the store DOES hold is not part of this question".

Cause 2 — [mismatch] datazone.post-lineage-event-to-deleted-domain-rejected
  check_datazone_post_lineage_event_to_deleted_domain_rejected.py line 130:
    assert got == ("AccessDeniedException", "User is not permitted to perform operation: PostLineageEvent")
    AssertionError: posting to the deleted domain gave ('ResourceNotFoundException', 'Domain dzd_0mxtkoavc00001 not found')
  The check posted the identical OpenLineage COMPLETE run event to the live domain first (that post returned 200 and echoed the domain id), then deleted the domain, waited until GetDomain reported DELETED or 404/403, and re-posted the same event. The domain id in the message is a per-run value; the requirement is the 403/AccessDeniedException class and the message template "User is not permitted to perform operation: <OperationName>".
  Handler: services/service-com-amazonaws-datazone-datazone/src/ops/post_lineage_event.rs lines 176-197 — the denial branch (state::not_permitted_message(Self::NAME)) is gated on authorizes_domain, which a stored DELETED record still satisfies, so control reaches the live_domain() miss branch that answers state::domain_not_found_message().
  State: services/service-com-amazonaws-datazone-datazone/src/state.rs lines 4498-4500 (domain_not_found_message = "Domain {id} not found"), 4511-4513 (not_permitted_message = "User is not permitted to perform operation: {operation}"), 3824-3829 (live_domain excludes DELETED).

Cause 3 — [mismatch] datazone.query-graph-pages-upstream-jobs-after-write and [mismatch] datazone.query-graph-unissued-next-token-rejected
  Both report: "Error: Check timed out after 60.0s".
  Both create a domain, post one COMPLETE OpenLineage run event per job (jobs 'ingest'/'cleanse'/'aggregate' in the first check, 'extract'/'enrich' in the second), every event writing the SAME output dataset "<namespace>/dst", wait for each event to reach processingStatus SUCCESS, then poll QueryGraph(match=[{entityPattern:{entityType:"LINEAGE_NODE", identifier:"<namespace>/dst"}},{relationPattern:{relationType:"LINEAGE", relationDirection:"IN"}}]) for up to 120 s until the set of returned lineageNode.sourceIdentifier equals every job that wrote the dataset. The set never arrives, so the 60 s check budget expires inside that loop. The namespace and job names are per-run values; the requirement is that every job that wrote the dataset is reported, each exactly once.
  State: services/service-com-amazonaws-datazone-datazone/src/state/graph_query.rs lines 97-133 (graph_traversal walks `node.latest_version()` only) and lines 140-146 (relation_neighbors reads that single version's upstream_node_ids/downstream_node_ids); module doc lines 18-20 state the latest-version rule explicitly.
  Model: QueryGraph POST /v2/domains/{domainIdentifier}/graph/query -> 200 { items, nextToken }; match @length 2..2; maxResults @range 1..50; nextToken @length 1..8192; @paginated items/nextToken.

## Steps to Reproduce
Cause 1 (DeleteDomain repeat accepted):
1. CreateDomain(name=<unique>, domainExecutionRole=<a datazone.amazonaws.com-assumable role>); poll GetDomain until status AVAILABLE.
2. DeleteDomain(identifier=<domainId>, skipDeletionCheck=true) -> 202 {"status": "DELETED"}.
3. Poll GetDomain until it reports DELETED or answers not-found/denied.
4. Call DeleteDomain(identifier=<domainId>, skipDeletionCheck=true) AGAIN.
   Observed: HTTP 202 {"status": "DELETED"}.
   Expected: 404 ResourceNotFoundException, or 403 AccessDeniedException with an empty message.
5. Replay check datazone.domain-create-and-delete-lifecycle.

Cause 2 (PostLineageEvent to a deleted domain):
1. Create a domain as above and wait for AVAILABLE.
2. PostLineageEvent(domainIdentifier=<domainId>, event=<OpenLineage COMPLETE run event>) -> 200 echoing domainId.
3. DeleteDomain(identifier=<domainId>, skipDeletionCheck=true); poll GetDomain until DELETED or gone.
4. PostLineageEvent the SAME event to the SAME domainIdentifier.
   Observed: 404 ResourceNotFoundException "Domain <domainId> not found".
   Expected: 403 AccessDeniedException "User is not permitted to perform operation: PostLineageEvent".
5. Replay check datazone.post-lineage-event-to-deleted-domain-rejected.

Cause 3 (QueryGraph loses a dataset's other producers):
1. In a fresh AVAILABLE domain, PostLineageEvent once per job for two or three DIFFERENT jobs in the same namespace, each event reading {namespace, name: "src"} and writing the same output {namespace, name: "dst"}; poll GetLineageEvent until each reaches processingStatus SUCCESS.
2. QueryGraph(domainIdentifier=<domainId>, match=[{entityPattern:{entityType:"LINEAGE_NODE", identifier:"<namespace>/dst"}},{relationPattern:{relationType:"LINEAGE", relationDirection:"IN"}}]).
   Observed: only the job of the most recently posted event is reported.
   Expected: one item per job that wrote the dataset, each typeName "amazon.datazone.JobLineageNodeType", sourceIdentifier "<namespace>.<job>", each listing the dst node id in downstreamLineageNodeIds.
3. Repeat with maxResults=1 and follow nextToken: AWS pages one job at a time, each job exactly once, no nextToken on the last page; the issued token keeps working while a forged or altered token is refused 400 ValidationException "The token is malformed".
4. Replay checks datazone.query-graph-pages-upstream-jobs-after-write and datazone.query-graph-unissued-next-token-rejected.
