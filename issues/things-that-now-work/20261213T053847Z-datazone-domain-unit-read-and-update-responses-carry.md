Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-root-domain-unit-owner-handover
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-root-domain-unit-owner-handover datazone-update-domain-unit-renames-and-redescribes
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.owners[*].user.userId
Issue-Key: datazone|UpdateDomainUnit|2xx->2xx|$.lastUpdatedBy
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636

# datazone domain-unit read and update responses carry stale owners and omit lastUpdatedBy

> _Note: this issue was identified against the code base at commit `ff69e1d639a7a019e1ae6e0bd3930e01bb4ca636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainUnit

## Description
The DomainUnit read/update serializers do not reflect the domain unit's mutable bookkeeping: the owner list served by GetDomainUnit is never updated by an ownership change, and UpdateDomainUnit never populates the modeled lastUpdatedBy member. 2 net-new causes are bundled here.

Cause 1 of 2 — GetDomainUnit keeps reporting the previous owner after an owner handover.
AWS: Smithy GetDomainUnit -> GET /v2/domains/{domainIdentifier}/domain-units/{identifier}, 200, output member `owners` (target DomainUnitOwners, @required, @length max 20) whose entries are {"user": {"userId": <user-profile id>}}. After AddEntityOwner for a new principal followed by RemoveEntityOwner for the previous one on the same domain unit, the recorded GetDomainUnit reports exactly the surviving owner's user-profile id — i.e. GetDomainUnit reads the same owner state that ListEntityOwners does, so the two agree. The concrete ids in the recording are one run's values; the requirement is that the id returned is the user-profile id of the principal that owns the unit at that moment.
Emulator: returns 200 but `owners[0].user.userId` is still the original creator's user-profile id — the handover was never applied to the owner state GetDomainUnit reads, so the removed owner is reported as the current owner indefinitely.
Why: the root domain unit's owner list is the root of DataZone authorisation. A client that re-reads the domain unit to confirm a handover sees the stale principal, so it believes ownership never moved (or, in the opposite direction, keeps granting against a principal that no longer owns the unit). GetDomainUnit and ListEntityOwners disagreeing about the same unit also makes neither usable as the source of truth.
Emulator: see also open issue 20261209T121748Z-datazone-entity-owners-and-iam-user-profiles-are.md, whose cause 5 reports the same lost handover on the ListEntityOwners path; that issue does not carry this GetDomainUnit step's replay key, so the GetDomainUnit read path is filed here and must be re-replayed separately.
Fix: the Add/RemoveEntityOwner handlers' writes into domain-unit owner state, and the GetDomainUnit handler/serializer reading that same owner state rather than a creator field captured at CreateDomainUnit time.
Traces: datazone-root-domain-unit-owner-handover#task#9.

Cause 2 of 2 — UpdateDomainUnit omits lastUpdatedBy from its response.
AWS: Smithy UpdateDomainUnit -> PUT /v2/domains/{domainIdentifier}/domain-units/{identifier}, @http code 200, output members include `createdBy` (CreatedBy) and `lastUpdatedBy` (UpdatedBy) alongside createdAt/lastUpdatedAt. The recorded response to a rename/redescribe carries lastUpdatedBy — the user-profile id of the caller that performed the update (a per-run value; the requirement is that the member is present and names the updating principal).
Emulator: the `lastUpdatedBy` key is absent from the UpdateDomainUnit response body entirely (got None).
Why: a client that renders or audits "last modified by" after a domain-unit edit gets null, and SDK consumers that treat the modeled member as always-present on a mutation response see no record of who made the change; change-tracking and approval flows lose attribution.
Fix: the UpdateDomainUnit handler must stamp the calling principal's user-profile id onto the domain unit's update bookkeeping in state, and its output serializer must emit lastUpdatedBy (as GetDomainUnit's serializer already models it).
Traces: datazone-update-domain-unit-renames-and-redescribes#task#5.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (score 64.0%, 63 divergence clusters).

Cause 1 — datazone-root-domain-unit-owner-handover#task#9, GetDomainUnit, status expected 200 / actual 200:
  "$.owners[0].user.userId: value_mismatch (expected '000001a2-6de0-9319-0000-000000000003', got 'e398d0a2-f1b6-4c5d-8e7a-0b9c1d2e3f40')"
The expected value is the user-profile id of the principal the fixture handed ownership to; the actual value is the domain creator's user-profile id, which the emulator also returns as createdBy/updatedBy on every other datazone entity in this corpus — i.e. the owner list is a fixed creator field, not owner state. The sibling cluster in the same fixture (#task#8, ListEntityOwners) shows the identical stale id and even times out polling for the new owner after 30 attempts; that one is owned by 20261209T165818Z/20261209T121748Z-datazone-entity-owners-and-iam-user-profiles-are.md, the GetDomainUnit cluster is not.
Model: GetDomainUnit output `owners` -> DomainUnitOwners, @required, @length max 20; errors AccessDenied 403 / NotFound 404 / Validation 400 / Unauthorized 401 / Throttling 429 / InternalServer 500.

Cause 2 — datazone-update-domain-unit-renames-and-redescribes#task#5, UpdateDomainUnit, status expected 200 / actual 200:
  "$.lastUpdatedBy: missing (expected '<shaped-not-asserted>', got None)"
Model: UpdateDomainUnit (PUT, @idempotent, @http 200) output includes createdBy (CreatedBy) and lastUpdatedBy (UpdatedBy); the member is absent from the emulator's body.

## Steps to Reproduce
Cause 1 (GetDomainUnit stale owners):
1. CreateDomain, then take the root domain unit id (ListDomainUnitsForParent / the domain's rootDomainUnitId).
2. POST /v2/domains/{domainId}/entities/DOMAIN_UNIT/{domainUnitId}/addOwner for a second principal.
3. POST .../removeOwner for the original owner.
4. GET /v2/domains/{domainId}/domain-units/{domainUnitId} — the response's owners[0].user.userId is still the original (creator) user-profile id instead of the principal added in step 2.
5. Replay fixture datazone-root-domain-unit-owner-handover step task#9.

Cause 2 (UpdateDomainUnit lastUpdatedBy):
1. CreateDomain, then CreateDomainUnit under the root domain unit.
2. PUT /v2/domains/{domainId}/domain-units/{domainUnitId} with a new name and description.
3. Inspect the 200 response body — no lastUpdatedBy key is present (createdAt/lastUpdatedAt are).
4. Replay fixture datazone-update-domain-unit-renames-and-redescribes step task#5.
