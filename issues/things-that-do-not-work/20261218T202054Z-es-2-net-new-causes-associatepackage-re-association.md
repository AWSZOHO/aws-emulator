Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-domain-dictionary-associations
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-domain-dictionary-associations opensearch-list-domain-maintenances-enum-edges
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|AssociatePackage|4xx->2xx|$.message
Issue-Key: es|AssociatePackage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: es|AssociatePackage|4xx->2xx|status
Issue-Key: es|ListDomainMaintenances|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 712a63f19718ce40c6bdfb2aedfa44fa6c14a40b

# es: 2 net-new causes — AssociatePackage re-association conflict is not refused, and the ListDomainMaintenances enum set advertises a value AWS does not model

> _Note: this issue was identified against the code base at commit `712a63f19718ce40c6bdfb2aedfa44fa6c14a40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackage

## Description
Two net-new divergences on the `es` service, both in refusal paths of the OpenSearch/Elasticsearch control plane: a conflicting package association is admitted instead of refused, and a validation refusal advertises an enum value set that is not the modeled one. They are bundled because they share one service and one verdict; a fixer must close BOTH before submitting.

=== Cause 1 of 2: AssociatePackage does not refuse re-association of a package already in the desired state (fixture opensearch-domain-dictionary-associations, step task#12) ===

AWS: Smithy (com.amazonaws.opensearch#AssociatePackage, mirrored by com.amazonaws.elasticsearchservice#AssociatePackage) binds POST /packages/associate/{PackageID}/{DomainName} and models ConflictException with httpError 409 — documented as "An error occurred because the client attempts to remove a resource that is currently in use." (shape com.amazonaws.opensearch#ConflictException, member `message` -> ErrorMessage). AssociatePackage is not idempotent: when the named package is already associated with the named domain — i.e. already in the state the request asks for — AWS refuses the second call rather than re-running the association. The recorded response for that second call is HTTP 409 with the error-type header `x-amzn-errortype` set and a JSON body whose `message` is "Package is already in desired state". That message is entirely FIXED text for this error class — it carries no request- or state-derived variable part (no package id, no domain name, no timestamp), so it must be reproduced verbatim.

Emulator: the second AssociatePackage answers HTTP 200 with a DomainPackageDetails success body. The replay reports `status: expected 409, got 200`, `$.message: missing (expected 'Package is already in desired state', got None)`, and `$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)` — so there is no status, no error-type header and no message at all, not merely wrong wording.

Why: a client that associates a package to a domain and retries (or whose orchestration re-issues the association) cannot tell a fresh association from a redundant one. Every SDK surfaces the 200 as a successful association and returns DomainPackageDetails, so code that branches on ConflictException to mean "already associated, continue" never takes that branch, and code that counts successful associations double-counts. Worse, the emulator presumably re-runs the association side effects on a package that is already attached, so the domain's association state can be mutated by a call AWS would have rejected outright.

Fix: the AssociatePackage handler's pre-condition check — before performing the association it must look up whether (PackageID, DomainName) is already associated in domain-package state and, if so, return the modeled ConflictException (409) with the fixed message above and the `x-amzn-errortype` header, instead of falling through to the success serializer.

Related open issues that do NOT cover this step: 20261216T171453Z-opensearch-a-second-updatepackage-on-an-available-package.md concerns UpdatePackage's BaseException "Operation not allowed. The package is not in desired state." (a different operation, error class and message), and 20261217T093707Z-opensearch-6-net-new-causes-the-domain-active.md concerns the package-association WAIT never settling, not the conflict refusal. Neither carries this replay key.

=== Cause 2 of 2: ListDomainMaintenances Status enum refusal advertises a non-modeled SUCCESS value (fixture opensearch-list-domain-maintenances-enum-edges, step task#3) ===

AWS: Smithy (com.amazonaws.opensearch#ListDomainMaintenances) binds GET /2021-01-01/opensearch/domain/{DomainName}/domainMaintenances with `Status` as an httpQuery member targeting the enum shape com.amazonaws.opensearch#MaintenanceStatus. That enum has EXACTLY five values: PENDING, IN_PROGRESS, COMPLETED, FAILED, TIMED_OUT. There is no SUCCESS member. An out-of-set value is refused with ValidationException (httpError 400), whose message follows AWS's standard constraint sentence. In that sentence the fixed text is "<n> validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]"; the variable parts are the error count, the rejected value taken from the request, the wire member name taken from the request binding (`status`), and the value list, which must be the operation's modeled enum value set and nothing else.

Emulator: it answers the correct 400 but renders the wrong value list. Replay reports `$.message: value_mismatch (expected "1 validation error detected: Value 'CANCELLED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [TIMED_OUT, IN_PROGRESS, COMPLETED, PENDING, FAILED]", got "1 validation error detected: Value 'CANCELLED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCESS, TIMED_OUT, IN_PROGRESS, COMPLETED, PENDING, FAILED]")". The emulator's set has a sixth member, SUCCESS, prepended; the other five and their order match. ('CANCELLED' here is just the rejected value supplied by that recording — the requirement is that whatever value the request supplies is echoed, not that value specifically.)

Why: the enum value set in this message is the documentation a client gets for which filter values are legal. A caller (or a generated client, or a human reading the refusal) that takes SUCCESS from the message and retries with `status=SUCCESS` gets a second refusal from real AWS, because SUCCESS is not a MaintenanceStatus. The refusal therefore actively misdirects the retry it exists to guide, and any test asserting on the advertised value set disagrees with AWS.

Fix: the ListDomainMaintenances request validation's enum-constraint message rendering — the value list must be generated from the MaintenanceStatus enum as modeled for this operation, not from a wider internal maintenance-status set that includes a SUCCESS state the API does not expose.

Related open issues that do NOT cover this step: 20261209T121148Z-opensearch-constraint-refusal-message-text-diverges-from-aws.md covers constraint-refusal text on four OTHER validation paths (and owns the ListInstanceTypeDetails pattern-anchor cluster), and 20261216T103004Z-es-instance-type-reference-data-and-enum-set.md owns the instance-type enum set on DescribeInstanceTypeLimits. Neither carries the ListDomainMaintenances replay key.

Traces: Cause 1 — opensearch-domain-dictionary-associations#task#12. Cause 2 — opensearch-list-domain-maintenances-enum-edges#task#3.

## Evidence
Cause 1 — fixture opensearch-domain-dictionary-associations, step task#12, operation AssociatePackage, service es.
  Expected (recorded AWS): HTTP 409; body $.message = "Package is already in desired state"; header x-amzn-errortype present.
  Actual (emulator): HTTP 200; $.message absent (None); x-amzn-errortype absent (None).
  Replay detail verbatim: "status: expected 409, got 200\n$.message: missing (expected 'Package is already in desired state', got None)\n$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)"
  divergence_key: service=es|AssociatePackage|status=409->200|keys=$.message,$headers.x-amzn-errortype,status
  Model: com.amazonaws.opensearch#AssociatePackage errors include ConflictException (errorKind client, httpError 409); ConflictException members: {message -> ErrorMessage}.

Cause 2 — fixture opensearch-list-domain-maintenances-enum-edges, step task#3, operation ListDomainMaintenances, service es.
  Expected (recorded AWS), HTTP 400: "1 validation error detected: Value 'CANCELLED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [TIMED_OUT, IN_PROGRESS, COMPLETED, PENDING, FAILED]"
  Actual (emulator), HTTP 400: "1 validation error detected: Value 'CANCELLED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCESS, TIMED_OUT, IN_PROGRESS, COMPLETED, PENDING, FAILED]"
  Delta: a non-modeled value SUCCESS is advertised as a legal MaintenanceStatus. Status code and the rest of the sentence agree.
  divergence_key: service=es|ListDomainMaintenances|status=400->400|keys=$.message
  Model: com.amazonaws.opensearch#ListDomainMaintenances input member Status -> MaintenanceStatus (httpQuery "status"); com.amazonaws.opensearch#MaintenanceStatus values = [PENDING, IN_PROGRESS, COMPLETED, FAILED, TIMED_OUT] — SUCCESS is not a member.

## Steps to Reproduce
Cause 1 (AssociatePackage conflict):
1. Replay fixture `opensearch-domain-dictionary-associations` against the emulator and stop at step `task#12`.
2. Equivalently by hand: create a package and a domain, call AssociatePackage(PackageID, DomainName) once and let it succeed, then call AssociatePackage with the SAME PackageID and DomainName again.
3. Observe the second call: the emulator answers HTTP 200 with a DomainPackageDetails body. AWS answers HTTP 409 with the x-amzn-errortype header and body {"message":"Package is already in desired state"}.

Cause 2 (ListDomainMaintenances enum set):
1. Replay fixture `opensearch-list-domain-maintenances-enum-edges` against the emulator and stop at step `task#3`.
2. Equivalently by hand: GET /2021-01-01/opensearch/domain/<domainName>/domainMaintenances?status=CANCELLED (any value outside the MaintenanceStatus enum).
3. Observe the 400 body's `message`: the advertised enum value set begins with SUCCESS, which is not a modeled MaintenanceStatus. AWS advertises exactly [TIMED_OUT, IN_PROGRESS, COMPLETED, PENDING, FAILED].

Re-replay both fixture steps above to confirm a fix; closing only one leaves the other divergence live.
