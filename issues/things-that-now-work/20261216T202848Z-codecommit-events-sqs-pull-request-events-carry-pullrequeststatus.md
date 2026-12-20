Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit__events__sqs.approve-then-revoke-reach-a-queue-as-approval-status-approve-and-revoke codecommit__events__sqs.source-branch-push-reaches-a-queue-with-the-pull-request-state-at-the-update codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event
Issue-Key: codecommit__events__sqs.approve-then-revoke-reach-a-queue-as-approval-status-approve-and-revoke|run#30|AssertionError|assert d["pullRequestStatus"] == "Open", (
Issue-Key: codecommit__events__sqs.source-branch-push-reaches-a-queue-with-the-pull-request-state-at-the-update|run#40|AssertionError|assert d["pullRequestStatus"] == "Open", (
Issue-Key: codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id|_drain#33|Timeout|return got
Issue-Key: codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event|_drain#32|Timeout|return got
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# codecommit__events__sqs: pull-request events carry pullRequestStatus 'OPEN' instead of 'Open', and approval-rule-template association events are never published (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostCommentForPullRequest

## Description
Cause 1 of 2: the pullRequestStatus field of CodeCommit pull-request events is serialized in upper case.
AWS: recorded behavior only for the event detail (the wire enum PullRequestStatusEnum is OPEN|CLOSED, but the EVENT detail renders the status in CodeCommit's CamelCase form). Every pull-request event detail the recordings carry — the approval-state-change events for an approve and a revoke, and the pull-request-updated event raised by a source-branch push — reports pullRequestStatus 'Open' while the pull request is open.
Emulator: the event detail reports pullRequestStatus 'OPEN'.
Why: an event rule that filters on {"detail":{"pullRequestStatus":["Open"]}} (the value AWS publishes) matches nothing, so downstream automation on open pull requests never fires.
Failing checks: codecommit__events__sqs.approve-then-revoke-reach-a-queue-as-approval-status-approve-and-revoke, codecommit__events__sqs.source-branch-push-reaches-a-queue-with-the-pull-request-state-at-the-update

Cause 2 of 2: approval-rule-template association and disassociation publish no event.
AWS: recorded behavior only. AssociateApprovalRuleTemplateWithRepository and its disassociation each publish one CodeCommit event mapping the repository name to its repositoryId, and an associate naming a repository that does not exist is refused and publishes nothing while the control event of the same run still arrives.
Emulator: no association/disassociation event ever reaches the rule's queue; both checks are killed at the 60 s cap.
Why: auditing or reacting to approval-rule-template coverage changes is impossible, and the negative case (refused associate emits nothing) cannot be distinguished from the emulator emitting nothing at all.
Failing checks: codecommit__events__sqs.approval-rule-template-single-associate-and-disassociate-events-map-the-repository-to-its-id, codecommit__events__sqs.approval-rule-template-associate-rejected-for-a-missing-repository-emits-no-association-event

Fix: cause 1 in the CodeCommit event-detail serializer (pull-request status rendering); cause 2 in the Associate/DisassociateApprovalRuleTemplateWithRepository handlers' event publisher.

Related open issue, which does NOT carry these checks' replay keys: 20261207T205054Z-codecommit-events-sqs-a-putevents-event-from-a.md.

Traces: the four failing checks named above.

## Evidence
Cause 1 — Expected detail.pullRequestStatus == 'Open'. Actual: AssertionError: an approval event reports pullRequestStatus 'OPEN', expected 'Open'; AssertionError: pullRequestStatus is 'OPEN', expected 'Open'.
Cause 2 — Expected one association and one disassociation event naming the repository and its repositoryId. Actual: both checks fail with 'Check timed out after 60.0s' with no event delivered.

## Steps to Reproduce
Cause 1: create a repository and a pull request, subscribe a queue to a CodeCommit rule, then approve and revoke the approval, and push to the source branch; read detail.pullRequestStatus from the delivered events.
Cause 2: create an approval rule template, AssociateApprovalRuleTemplateWithRepository then DisassociateApprovalRuleTemplateFromRepository, and read the queue; also associate against a non-existent repository and confirm the refusal emits nothing.

## Resolution

Cause 1 is FIXED. A published pull-request event's `detail` now spells the pull request's state
the way CodeCommit spells it for a consumer — the first letter capitalised and the rest lower
case — instead of the upper-case form the modelled enum gives an API response, and it carries
whether the merge has been made in the same spelling. The one renderer of that `detail`
(`services/.../src/state/pull_request_events.rs`) decides it once, so every kind of
pull-request change publishes the same spellings; the API responses are untouched and still
carry the modelled enum value and the modelled boolean. Both of this cause's checks pass on
replay.

Cause 2 is DECLINED as a defect of this checkout: the publication it asks for is implemented
and delivered. Each of the four association operations renders its change from the stored
template and the stored repositories and publishes it onto the account's default bus
(`src/ops/associate_approval_rule_template_with_repository.rs`,
`src/ops/disassociate_approval_rule_template_from_repository.rs` and their batch siblings, over
`src/state/approval_rule_template_events.rs`), and a refused associate writes nothing and so
publishes nothing. `tests/all/approval_rule_template_association_events.rs` now pins both
halves end to end — this service, EventBridge and Amazon SQS on one engine, a rule carrying the
consumer's own pattern shape (two `source` values, one of them a custom source, and a
content-based `prefix` filter nested under `detail`) and a LONG-POLLING `ReceiveMessage` behind
it — and both envelopes, with the repository mapped to its `repositoryId` and the repository's
ARN as the one `resources` entry, are handed over at once, while the refused associate hands
over nothing but the consumer's own probe. The two checks nonetheless still end at the
harness's 60 s cap, in the same place and for the same reason the sibling check of this suite
does (see the Resolution of
`issues/things-that-now-work/20261216T141004Z-codecommit-events-sqs-the-stale-parent-negative-delivery.md`):
the scenario's own `ReceiveMessage` waits consume the budget, and returning from those waits
early is a fidelity regression rather than a fix.
