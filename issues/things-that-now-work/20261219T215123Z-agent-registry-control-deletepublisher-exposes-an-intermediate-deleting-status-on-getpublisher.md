Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-registry-control.publisher-lifecycle-lists-until-deleted
Issue-Shape-Id: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Key: agent-registry-control.publisher-lifecycle-lists-until-deleted|_not_found#28|AssertionError|assert got["status"] == "ACTION_REQUIRED", (
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Trace-Services: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 2d5020d2e77338d1c46e88267f83bdc906b8cdd6

# DeletePublisher exposes an intermediate DELETING status on GetPublisher, which AWS never serves for a publisher deleted from ACTION_REQUIRED

> _Note: this issue was identified against the code base at commit `2d5020d2e77338d1c46e88267f83bdc906b8cdd6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeletePublisher

## Description
One net-new root cause in the agent-registry-control publisher lifecycle, grounded in the failing behavioral check agent-registry-control.publisher-lifecycle-lists-until-deleted. Note on what is already filed: the open issue 20261216T210738Z-agent-registry-control-publisher-surface-unvalidated-domain-malformed.md lists this same check id, but its replay key for it is the publisherArn-shape assertion (`assert re.match(shape, arn)`), which no longer fires — the check now gets past the ARN assertions and fails later, inside the post-delete read, on a cause that issue does not describe. The other open agent-registry-control issue (20261218T121209Z, GetPublisher timestamp serialization / refusal messages / ListPublisherAssociations 403) does not cover the delete transition either.

Cause 1 of 1: DeletePublisher moves the publisher into DELETING and GetPublisher serves that status, where AWS serves either the publisher's unchanged pre-delete status or not-found.
AWS: recorded behavior only for the transition. The recorded publisher lifecycle shows that after DeletePublisher answers HTTP 204 for an unverified publisher (status ACTION_REQUIRED) that holds no registry-record associations, every subsequent GetPublisher for that ARN answers one of exactly two things: the publisher with its status still ACTION_REQUIRED, or ResourceNotFoundException (HTTP 404) with the message "Publisher not found." — that whole message is fixed text with no request- or state-derived parts. A DELETING status is never observed on this path. Smithy does define it: GetPublisher output member `status` targets VerificationStatus (required, enum values ACTION_REQUIRED, ACTIVE, FAILED, SUSPENDED, DELETING), whose DELETING value is documented "A delete is in progress. You can't associate registry records with the publisher." — so the value exists in the model, but the recording shows a publisher deleted out of ACTION_REQUIRED is not published in it. Smithy: DeletePublisher is DELETE /publishers/{publisherArn} with modeled success 204 and errors ConflictException (409, "while the publisher has associations or another delete is in progress") and ResourceNotFoundException (404).
Emulator: the DeletePublisher handler rewrites the publisher's status to DELETING, clears statusReason, bumps updatedAt and arms a timed removal; the very next GetPublisher therefore returns a 200 whose `status` is "DELETING" (replay: AssertionError: a deleted publisher read back as 'DELETING'). The resource is only removed when the armed transition comes due, so there is a window in which the publisher is readable in a status AWS does not serve here.
Why: a client that waits out a delete by polling GetPublisher and treating anything other than the pre-delete status or 404 as a failure (which is what AWS's observable behavior licenses) breaks on a status it never sees against AWS. The window has a second consequence on the same path: while the publisher sits in DELETING, a repeated DeletePublisher is refused 409 ConflictException ("another delete is in progress") instead of the 404 ResourceNotFoundException "Publisher not found." that AWS answers once the delete has taken effect, so idempotent delete-again code takes the wrong branch.
Fix: the DeletePublisher handler's state transition — the branch that sets the publisher to PUBLISHER_DELETING and arms the deferred removal — in services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/delete_publisher.rs (handle, the block ending in `publisher.status = crate::state::PUBLISHER_DELETING`), together with whatever GetPublisher/ListPublishers echo from that state. A publisher deleted from ACTION_REQUIRED with no associations must not be published in DELETING: it must read back unchanged until it is gone, and then answer ResourceNotFoundException 404 with "Publisher not found."
Traces: agent-registry-control.publisher-lifecycle-lists-until-deleted

## Evidence
Check agent-registry-control.publisher-lifecycle-lists-until-deleted, in the post-delete read loop (_not_found -> GetPublisher):

  AssertionError: a deleted publisher read back as 'DELETING'
  (check_agent_registry_control_publisher_lifecycle_lists_until_deleted.py line 79:
   assert got["status"] == "ACTION_REQUIRED", f"a deleted publisher read back as {got['status']!r}")

Expected, per the recording: after DeletePublisher answers 204, GetPublisher for the ARN either returns the publisher with status ACTION_REQUIRED (unchanged) or raises ResourceNotFoundException with the message "Publisher not found."
Actual: GetPublisher returns 200 with status 'DELETING'.

Emulator source confirming the transition: services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/delete_publisher.rs lines 242-252 — "Deletion is asynchronous, the way the model's DELETING verification status says": publisher.status = crate::state::PUBLISHER_DELETING; publisher.pending = Some(DueTransition::after_async_span(PublisherTransition::Removed)). Lines 233-240 of the same file are the branch that turns a delete-again inside that window into 409 ConflictException rather than 404 ResourceNotFoundException.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (the emulator boots and serves agent-registry-control).
2. CreatePublisher with value={'domain': '<label>.example.com'} — the publisher comes back status ACTION_REQUIRED with a domainChallenge, and holds no registry-record associations.
3. DeletePublisher(publisherArn=<arn>) — answers HTTP 204.
4. Immediately GetPublisher(publisherArn=<arn>). The emulator answers 200 with status 'DELETING'; AWS answers either the publisher with status still 'ACTION_REQUIRED' or ResourceNotFoundException 404 'Publisher not found.'
5. In the same window, call DeletePublisher(publisherArn=<arn>) again: the emulator refuses with ConflictException 409 ("another delete is in progress") instead of ResourceNotFoundException 404 'Publisher not found.'
