Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pcs.create-cluster-tag-map-over-fifty-entries-rejected pcs.list-compute-node-groups-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs.create-cluster-tag-map-over-fifty-entries-rejected|run#8|AssertionError|assert got == ("ValidationException", "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal
Issue-Key: pcs.list-compute-node-groups-max-results-out-of-range-rejected|run#13|AssertionError|assert got == ("ValidationException", "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or e
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 3aa677520f0a0d37dab1ef01f85718c1709a592c

# pcs ValidationException count prefix: constraint refusals on CreateCluster 'tags' and ListComputeNodeGroups 'maxResults' render "1 validation error(s) detected" instead of AWS's "1 validation error detected"

> _Note: this issue was identified against the code base at commit `3aa677520f0a0d37dab1ef01f85718c1709a592c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Two net-new root causes, both in the pcs crate's ValidationException message rendering. In each the HTTP status (400) and the error code (ValidationException) are correct and the constraint clause and member path are correct, but the leading count prefix of the message is emitted as "<n> validation error(s) detected: " where AWS PCS emits "<n> validation error detected: ". The message text of an error is part of the contract, so each is a divergence.

Shared message rule (applies to both causes). AWS: Smithy com.amazonaws.pcs#ValidationException is modelled on both operations with httpError 400 (smithy_query, com-amazonaws-pcs-awsparallelcomputingservice.json: CreateCluster errors include ValidationException client/400; ListComputeNodeGroups errors include ValidationException client/400). The recorded sentence for a PCS input-constraint refusal is:
  "<n> validation error detected: Value at '<memberPath>' failed to satisfy constraint: <constraint clause>"
Its FIXED text is " validation error detected: Value at '" ... "' failed to satisfy constraint: " — the word "error" is NOT followed by a literal "(s)". Its VARIABLE parts are the error count <n> (how many members were rejected), the member path <memberPath> taken from the request shape, and the constraint clause rendered from the member's model trait (e.g. "Member must have length greater than or equal to 1" for @length(min:1), "Member must have value greater than or equal to 1" for @range(min:1)). This prefix form is the one the recorded PCS refusals use and is the same form already documented for PCS constraint refusals in open issue 20261210T111604Z-pcs-validationexception-omits-the-required-reason-and-fieldlist.md.

Cause 1 of 2: CreateCluster, tags map-length refusal. Failing check: pcs.create-cluster-tag-map-over-fifty-entries-rejected.
AWS: CreateCluster input member tags targets RequestTagMap with @length(min 1, max 200) (smithy_query, operation CreateCluster: tags -> RequestTagMap, length {min 1, max 200}). An empty tag map therefore breaks the minimum and AWS refuses the call 400 ValidationException with message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1" (fixed text as above; the variable parts are the count 1, the member path 'tags' from the request, and the bound 1 from the member's @length trait).
Emulator: answers 400 ValidationException with the right member path and the right clause but the wrong prefix: "1 validation error(s) detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1".
Note for the fixer: this check asserts the empty-map refusal FIRST, so it aborted there — the rest of the check (the 201-entry map refused with "Member must have length less than or equal to 200", the 51-entry map refused ServiceQuotaExceededException "The resultant tag set must not have more than 50 user tags.", ListClusters showing nothing was created, and the accepted exactly-50-entry map read back by ListTagsForResource) was never exercised and must be made to pass too.

Cause 2 of 2: ListComputeNodeGroups, maxResults range refusal. Failing check: pcs.list-compute-node-groups-max-results-out-of-range-rejected.
AWS: ListComputeNodeGroups input member maxResults targets MaxResults with @range(min 1, max 100) and default 10 (smithy_query, operation ListComputeNodeGroups: maxResults -> MaxResults, range {min 1, max 100}). maxResults=0 therefore breaks the minimum and AWS refuses the call 400 ValidationException with message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" (variable parts: the count, the member path 'maxResults', the bound 1 from the @range trait).
Emulator: answers 400 ValidationException with the right member path and clause but the prefix "1 validation error(s) detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
The companion assertion for maxResults=101 ("1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100") was not reached because the check aborted on maxResults=0; it carries the same prefix requirement.

Why: a client that matches, logs, or asserts on PCS's validation sentence — SDK integration tests, CLI output comparisons, support tooling that parses the count prefix out of the message, log-based alerting — sees a sentence that never occurs in AWS. The refusal class and status are right, so the defect surfaces purely as wrong error text, which is still part of the API contract.

Fix: the pcs crate's shared validation-refusal message formatter — the ValidationException construction used by the CreateCluster tag-map bound check and by the ListComputeNodeGroups maxResults bound check — must emit AWS's count prefix "<n> validation error detected: " for these refusal classes instead of the "error(s)" form. Related but NOT the same work item: open issue 20261211T234709Z-pcs-createcluster-name-pattern-refusal-validationexception-message-uses.md asserts the OPPOSITE rendering for the CreateCluster clusterName @pattern refusal (recorded there with the literal "(s)"), and open issue 20261210T111604Z-pcs-validationexception-omits-the-required-reason-and-fieldlist.md covers the missing reason/fieldList members and the interpolated rejected value on UpdateCluster/CreateComputeNodeGroup/UpdateComputeNodeGroup. Taken together these show the prefix must be driven per refusal/recorded form, not flipped globally in one direction — the current global "error(s)" rendering is what breaks the two checks here.

Traces: behavioral checks pcs.create-cluster-tag-map-over-fifty-entries-rejected and pcs.list-compute-node-groups-max-results-out-of-range-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 (20/27 passed). Both failures are verdict `mismatch` under service heading `### pcs`.

Cause 1 — pcs.create-cluster-tag-map-over-fifty-entries-rejected:
  File "check_pcs_create_cluster_tag_map_over_fifty_entries_rejected.py", line 105, in run
    assert got == ("ValidationException", "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1")
  AssertionError: an empty tag map gave ('ValidationException', "1 validation error(s) detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1")
Expected (AWS): HTTP 400, Error.Code ValidationException, Error.Message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1".
Actual (emulator): HTTP 400, Error.Code ValidationException, Error.Message "1 validation error(s) detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1" — only the count prefix differs (extra literal "(s)").

Cause 2 — pcs.list-compute-node-groups-max-results-out-of-range-rejected:
  File "check_pcs_list_compute_node_groups_max_results_out_of_range_rejected.py", line 112, in run
    assert got == ("ValidationException", "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1")
  AssertionError: maxResults=0 gave ('ValidationException', "1 validation error(s) detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1")
Expected (AWS): HTTP 400, Error.Code ValidationException, Error.Message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Actual (emulator): HTTP 400, Error.Code ValidationException, same sentence with the "(s)" prefix form.

Model evidence (smithy_query, services/service-com-amazonaws-pcs-awsparallelcomputingservice/smithy-model/com-amazonaws-pcs-awsparallelcomputingservice.json):
  CreateCluster.tags -> RequestTagMap, length {min 1, max 200}; errors include ValidationException (client, httpError 400) and ServiceQuotaExceededException (client, httpError 402).
  ListComputeNodeGroups.maxResults -> MaxResults, default 10, range {min 1, max 100}; errors include ValidationException (client, httpError 400).

In both cases the emulator produced the correct status, the correct error code, the correct member path and the correct constraint clause — the divergence is confined to the message's fixed count-prefix text.

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Create a VPC, a subnet in it and a security group (ec2 CreateVpc 10.0.0.0/16, CreateSubnet, CreateSecurityGroup) for the pcs networking input.
3. Cause 1: with botocore client-side parameter validation disabled (Config(parameter_validation=False)), call pcs CreateCluster with clusterName=<valid name>, scheduler={type: SLURM, version: 25.05}, size=SMALL, networking={subnetIds:[<subnet>], securityGroupIds:[<sg>]} and tags={} (an empty map, below the member's @length min of 1). The call is refused 400 ValidationException as expected; inspect Error.Message — it reads "1 validation error(s) detected: Value at 'tags' failed to satisfy constraint: Member must have length greater than or equal to 1" where AWS reads "1 validation error detected: ...".
4. Cause 2: create a cluster and wait until status ACTIVE, then (again with parameter validation disabled) call pcs ListComputeNodeGroups with clusterIdentifier=<pcs_ id> and maxResults=0, and again with maxResults=101. Both are refused 400 ValidationException as expected; inspect Error.Message — it uses the "1 validation error(s) detected: " prefix instead of "1 validation error detected: ".
5. Replay behavioral checks pcs.create-cluster-tag-map-over-fifty-entries-rejected and pcs.list-compute-node-groups-max-results-out-of-range-rejected to confirm; note that both checks abort on their first refusal assertion, so the later assertions in each (the 200-entry upper bound, the 51-entry ServiceQuotaExceededException, the accepted 50-entry map read back by ListTagsForResource, and the maxResults=101 upper bound) must also be made to pass.
