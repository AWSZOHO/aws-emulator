Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-root-domain-unit-owner-handover
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-root-domain-unit-owner-handover
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListEntityOwners|2xx->2xx|$.owners[*].user.userId
Issue-Key: datazone|GetDomainUnit|2xx->2xx|$.owners[*].user.userId
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 2384fcc4c9e5bd89ef8a103d0b5a4301de8009be

# datazone domain unit owner handover is never applied to owner reads

> _Note: this issue was identified against the code base at commit `2384fcc4c9e5bd89ef8a103d0b5a4301de8009be`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEntityOwners

## Description
This bundle carries 2 net-new causes, both rooted in the owner handover on a domain unit not being written to state: after ownership is transferred to a different user profile, both owner read paths still report the original caller. No open issue carries either replay key.

Cause 1 of 2: ListEntityOwners reports the pre-handover owner for the root domain unit.
AWS: Smithy datazone ListEntityOwners — GET /v2/domains/{domainIdentifier}/entities/{entityType}/{entityIdentifier}/owners, 200; output member owners (target EntityOwners, required). After AddEntityOwner adds a user-profile owner and RemoveEntityOwner drops the previous one, the list reflects the handover: owners[0].user.userId is the user profile the handover targeted. The recording polls this read, so AWS is expected to converge to the new owner; the specific userId in the recording is a per-run generated profile id, the requirement is that it is the profile the handover named and not the calling identity.
Emulator: keeps serving the original caller's user id in owners[0].user.userId, and never converges — the step polled 30 times and the value never changed.
Why: a client that hands a domain unit's ownership to another principal and then verifies the handover is told it did not happen. Authorization logic driven off the owner list keeps attributing the domain unit to the old owner, and a wait-for-handover loop never terminates.
Fix: the entity-owner state behind AddEntityOwner/RemoveEntityOwner — the owner mutation must be persisted against the domain unit so the owners list is recomputed from state rather than defaulting to the domain's creating identity.
Traces: datazone-root-domain-unit-owner-handover#task#8.

Cause 2 of 2: GetDomainUnit reports the pre-handover owner too.
AWS: Smithy datazone GetDomainUnit — GET /v2/domains/{domainIdentifier}/domain-units/{identifier}, 200; output member owners (target DomainUnitOwners, required, length max 20). It serves the same owner set as ListEntityOwners, so after the handover owners[0].user.userId is the handover's target user profile.
Emulator: serves the original caller's user id in owners[0].user.userId.
Why: the single-resource read disagrees with AWS the same way the list does, so a client cannot discover the current owner from either path and a console-style read of the domain unit shows the wrong responsible principal.
Fix: same component as Cause 1 — GetDomainUnit's owners projection must read the persisted owner set.
Traces: datazone-root-domain-unit-owner-handover#task#9.

## Evidence
Replay of fixture datazone-root-domain-unit-owner-handover (service datazone, both clusters verdict=mismatch, owned_by empty):

1) step task#8, ListEntityOwners, status 200->200: $.owners[0].user.userId: value_mismatch (expected the handover's target user-profile id, got the calling identity's id). Same path additionally: poll: not in [<target profile id>] after 30 attempt(s) — the value never converges.

2) step task#9, GetDomainUnit, status 200->200: $.owners[0].user.userId: value_mismatch (expected the handover's target user-profile id, got the calling identity's id).

The concrete ids in the recording are per-run generated values and are not themselves the requirement; the requirement is that both reads report the profile the handover targeted rather than the caller.

Smithy citations: ListEntityOwners output member owners -> EntityOwners (required), http GET /v2/domains/{domainIdentifier}/entities/{entityType}/{entityIdentifier}/owners code 200, paginated on owners; GetDomainUnit output member owners -> DomainUnitOwners (required, length max 20), http GET /v2/domains/{domainIdentifier}/domain-units/{identifier} code 200.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture datazone-root-domain-unit-owner-handover.
3. The fixture creates a second user profile, adds it as an owner of the root domain unit and removes the original owner.
4. Step task#8 calls ListEntityOwners for that domain unit (polling): observe owners[0].user.userId stays the calling identity for all 30 attempts instead of becoming the newly added user profile.
5. Step task#9 calls GetDomainUnit for the same domain unit: observe owners[0].user.userId is likewise still the calling identity.
