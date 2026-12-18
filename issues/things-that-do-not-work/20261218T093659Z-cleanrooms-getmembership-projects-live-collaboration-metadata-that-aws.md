Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-membership-update-and-leave
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-membership-update-and-leave
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetMembership|2xx->2xx|$.membership.collaborationCreatorDisplayName
Issue-Key: cleanrooms|GetMembership|2xx->2xx|$.membership.collaborationName
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: e9369f2c49f9d268e208d6a1fac1957ace52a75c

# cleanrooms GetMembership projects live collaboration metadata that AWS returns blank after the membership leaves the collaboration

> _Note: this issue was identified against the code base at commit `e9369f2c49f9d268e208d6a1fac1957ace52a75c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMembership

## Description
Cause 1 of 1: GetMembership returns the collaboration's name and the collaboration creator's display name denormalized from the live collaboration record, in a membership lifecycle state where AWS returns those two members empty.

AWS: recorded behavior only. The Smithy model (com.amazonaws.cleanrooms#Membership) marks both `collaborationName` (target CollaborationName, @required, @length min 1 max 100) and `collaborationCreatorDisplayName` (target DisplayName, @required, @length min 1 max 100) as required, and GetMembership (GET /memberships/{membershipIdentifier}, 200, output member `membership` @required) returns the whole Membership structure, so the model itself says nothing about when those members are blanked. What the recording shows is that at this point of the membership-update-and-leave lifecycle — a GetMembership issued on a membership after the update-and-leave sequence has run against its collaboration — the real service answered 200 with `membership.collaborationName` and `membership.collaborationCreatorDisplayName` both set to the empty string, while every other collaboration-identity member of the same response (collaborationId, collaborationArn, collaborationCreatorAccountId) still matched. So AWS stops surfacing the collaboration's human-readable metadata on that membership while continuing to surface its identifiers. Hypothesis: once the member has left / the collaboration is no longer resolvable for the caller, the service serves the membership from the membership record alone and the denormalized name/display-name columns come back blank rather than being re-resolved from the collaboration.

Emulator: answers the same GetMembership 200 but re-resolves both members from the still-present collaboration object, returning a non-empty collaboration name (the name carried in the recorded CreateCollaboration request, e.g. the probe-generated collaboration name) and a non-empty creator display name (the display name carried in that same request, e.g. 'owner'). Replay reports `$.membership.collaborationCreatorDisplayName: value_mismatch (expected '', got 'owner')` and `$.membership.collaborationName: value_mismatch (expected '', got 'sim2real-probe-cr-mbr-b9a36c7a8c')` — the two recorded values are, respectively, the fixed display-name literal and the per-run generated collaboration name from that fixture's request, and only the empty-vs-populated distinction is the requirement here, not those particular strings.

Why: a client that reads a membership to decide whether its collaboration is still live sees populated collaboration metadata from the emulator and concludes the collaboration is still joined and nameable. Against AWS the same read yields blank name and blank creator display name, which is how a client distinguishes a membership whose collaboration context it no longer holds; console-style UIs that render `collaborationName` will show a stale name instead of the blank AWS serves, and any assertion that the field became empty after leaving never fires.

Fix: the GetMembership handler's membership-to-response projection in the cleanrooms service crate — specifically the step that denormalizes collaboration name and collaboration creator display name onto the Membership output. It must take those two members from the membership record's own stored copy (blank once the member has left, matching AWS) rather than joining back to the live collaboration on every read; the identifier members (collaborationId, collaborationArn, collaborationCreatorAccountId) are already correct and must keep their current values.

Traces: cleanrooms-membership-update-and-leave#task#12 (GetMembership, expected 200 / actual 200, body members `$.membership.collaborationName` and `$.membership.collaborationCreatorDisplayName`). No open issue covers this cluster — the replay reports it with an empty owned_by, and the nearest open cleanrooms issues (20261209T181751Z-cleanrooms-success-responses-omit-modeled-members-and-mis.md, which is about omitted/defaulted members, and 20261216T053831Z-cleanrooms-cloudformation-cleanrooms-listtagsforresource-refuses-membership-scoped-child-arns-with.md) address different operations and a different fault.

## Evidence
Fixture cleanrooms-membership-update-and-leave, step task#12, operation GetMembership (service cleanrooms), verdict mismatch.
Expected status 200; actual status 200 (status itself agrees).
Body divergences reported by replay:
  $.membership.collaborationCreatorDisplayName: value_mismatch (expected '', got 'owner')
  $.membership.collaborationName: value_mismatch (expected '', got 'sim2real-probe-cr-mbr-b9a36c7a8c')
All other asserted members of $.membership — including collaborationId, collaborationArn and collaborationCreatorAccountId — matched, so the divergence is confined to the two denormalized human-readable collaboration members.
Smithy evidence: com.amazonaws.cleanrooms#Membership members collaborationName (@required, @length min 1 max 100) and collaborationCreatorDisplayName (@required, @length min 1 max 100); GetMembership http GET /memberships/{membershipIdentifier}, code 200, output member membership @required. The model places no condition on these members, so the blanking is recorded behavior only.
The recorded values 'owner' and 'sim2real-probe-cr-mbr-b9a36c7a8c' originate in that fixture's own CreateCollaboration request (a fixed literal and a per-run generated name); the requirement is that both members come back empty at this step, not that they carry any particular string.

## Steps to Reproduce
1. git clone the project and boot the emulator built from the checkout.
2. Replay wire fixture cleanrooms-membership-update-and-leave against it (replay_wire_corpus replays the whole corpus, including this fixture).
3. Let the fixture run its setup and the update-and-leave task sequence against the collaboration and membership it creates.
4. At step task#12 the fixture issues GET /memberships/{membershipIdentifier} (GetMembership) for that membership.
5. Observe the 200 response body: the emulator returns $.membership.collaborationName and $.membership.collaborationCreatorDisplayName populated from the live collaboration, whereas the recorded AWS response has both as the empty string. The step is reported as a mismatch on exactly those two JSON paths.
