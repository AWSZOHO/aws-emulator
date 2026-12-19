Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.cluster-snapshot-schedule-unknown-schedule-rejected redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster redshift.modify-event-subscription-missing-topic-rejected-keeps-the-current-topic redshift.parameter-group-name-differing-only-in-case-rejected-as-existing
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.cluster-snapshot-schedule-unknown-schedule-rejected|run#20|AssertionError|assert msg.startswith("Schedule '") and msg.endswith("' not found") and missing in msg, (
Issue-Key: redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster|run#15|AssertionError|assert alone == (400, "InvalidParameterCombination", "No modifications were requested"), (
Issue-Key: redshift.modify-event-subscription-missing-topic-rejected-keeps-the-current-topic|run#15|AssertionError|assert got == want, f"modifying to a missing topic answered {got!r}, expected {want!r}"
Issue-Key: redshift.parameter-group-name-differing-only-in-case-rejected-as-existing|run#12|AssertionError|assert message == f"{_DUP_HEAD}{named}{_DUP_TAIL}" and named and named == named.lower(), (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift refusals carry the emulator's own wording or the wrong error code on four operations (4 causes)

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyCluster

## Description
Four net-new causes where the emulator DOES refuse the request but with a message AWS never emits, and in one case with the wrong error code entirely. The existing open issue 20261209T113558Z-redshift-nine-net-new-rejection-defects-four-invalid.md covers a different set of refusals and carries none of these checks. Numbered below with their own failing check ids; all four must be closed.

Cause 1 of 4: ModifyClusterSnapshotSchedule's unknown-schedule message is the emulator's own sentence.
  AWS: Smithy: ModifyClusterSnapshotSchedule models SnapshotScheduleNotFoundFault (client error, httpError 400, awsQueryError code SnapshotScheduleNotFound). Its message is "Schedule '<ScheduleIdentifier>' not found" — the fixed text is "Schedule '" and "' not found", and the only variable part is the ScheduleIdentifier copied from the request.
  Emulator: 'No snapshot schedule found for schedule identifier <ScheduleIdentifier>' — different fixed text and a different shape (no quoting, identifier at the end).
  Why: a client that string-matches or logs AWS's not-found wording, or that parses the quoted identifier out of the message, fails to recognise the refusal.
  Fix: the ModifyClusterSnapshotSchedule handler's SnapshotScheduleNotFoundFault message template.
  Traces: redshift.cluster-snapshot-schedule-unknown-schedule-rejected

Cause 2 of 4: ModifyCluster weighs ClusterType against its enum even when ClusterType is the only member sent, so the wrong error class comes back.
  AWS: Smithy: ModifyCluster.ClusterType is an optional String with no enum trait, so the enum check is a server-side rule, not a model constraint. AWS evaluates WHETHER ANYTHING WOULD CHANGE first: a ClusterType sent with no NodeType and no NumberOfNodes requests no modification at all, so the call is refused with HTTP 400, code InvalidParameterCombination, message "No modifications were requested" (entirely fixed text) — the unlisted value is never reached. The enum check only applies beside a node type and count, where AWS answers 400 InvalidParameterValue "Invalid cluster type. Cluster type can be one of multi-node or single-node".
  Emulator: ModifyCluster(ClusterIdentifier=<id>, ClusterType="triple-node") answers (400, 'InvalidParameterValue', 'Invalid cluster type. Cluster type can be one of multi-node or single-node') — it applies the enum check unconditionally and never emits the no-modifications refusal.
  Why: a client distinguishing "my request was a no-op" from "my value is invalid" — a common idempotency/convergence pattern — gets the wrong branch, and retry logic keyed on InvalidParameterCombination never fires.
  Fix: the ModifyCluster handler's request ordering — detect a request that changes nothing and raise InvalidParameterCombination before any member-value validation.
  Traces: redshift.cluster-type-and-final-snapshot-id-edges-on-live-cluster

Cause 3 of 4: ModifyEventSubscription's missing-SNS-topic message is the emulator's own sentence.
  AWS: Smithy: ModifyEventSubscription models SNSTopicArnNotFoundFault (client error, httpError 404, awsQueryError code SNSTopicArnNotFound). Status (404) and code (SNSTopicArnNotFound) match; the message is "Failed to create Subscription. Topic: <SnsTopicArn> not found." — fixed text "Failed to create Subscription. Topic: " and " not found.", with the topic ARN copied from the request.
  Emulator: 'An Amazon SNS topic with the specified Amazon Resource Name (ARN) <SnsTopicArn> does not exist.' — wholly different fixed text.
  Why: a client surfacing or matching AWS's wording reports a message no AWS caller ever sees; message-based routing of this failure breaks.
  Fix: the ModifyEventSubscription handler's SNSTopicArnNotFoundFault message template.
  Traces: redshift.modify-event-subscription-missing-topic-rejected-keeps-the-current-topic

Cause 4 of 4: CreateClusterParameterGroup's duplicate-name message does not follow AWS's template.
  AWS: Smithy: CreateClusterParameterGroup models ClusterParameterGroupAlreadyExistsFault (client error, httpError 400, awsQueryError code ClusterParameterGroupAlreadyExists). Parameter group names are case-insensitive, so a name differing only in case collides; the message is "Parameter group " + the existing group's name + " already exists", and the name AWS names is the stored, LOWER-CASE form, not the mixed-case name the request sent.
  Emulator: a 58-character message that is not "Parameter group " + one lower-case name + " already exists" — the fixed text and/or the cased name diverge.
  Why: a client reading the colliding group's canonical (lower-case) name out of the message to recover gets nothing usable, and the duplicate refusal cannot be told apart from other 400s by wording.
  Fix: the CreateClusterParameterGroup handler's ClusterParameterGroupAlreadyExistsFault message template — emit AWS's fixed text and interpolate the stored lower-case group name.
  Traces: redshift.parameter-group-name-differing-only-in-case-rejected-as-existing

## Evidence
Cause 1 — "AssertionError: unknown schedule message 'No snapshot schedule found for schedule identifier sim2real-behav-rsched-gone-<suffix>'"; expected msg.startswith("Schedule '") and msg.endswith("' not found") (check line 162).

Cause 2 — "AssertionError: an unlisted ClusterType sent alone answered (400, 'InvalidParameterValue', 'Invalid cluster type. Cluster type can be one of multi-node or single-node')"; expected (400, 'InvalidParameterCombination', 'No modifications were requested') (check line 159). The sibling assertions in the same check confirm the enum message IS correct when NodeType+NumberOfNodes accompany it.

Cause 3 — "AssertionError: modifying to a missing topic answered (404, 'SNSTopicArnNotFound', 'An Amazon SNS topic with the specified Amazon Resource Name (ARN) arn:aws:sns:<region>:<acct>:absent-<suffix> does not exist.'), expected (404, 'SNSTopicArnNotFound', 'Failed to create Subscription. Topic: arn:aws:sns:<region>:<acct>:absent-<suffix> not found.')" (check line 77).

Cause 4 — "AssertionError: the duplicate-name message has 58 characters and is not 'Parameter group ' + one lower-case name + ' already exists'" (check line 97).

## Steps to Reproduce
1. Create an available single-node cluster. Call ModifyClusterSnapshotSchedule(ClusterIdentifier=<id>, ScheduleIdentifier=<a schedule that does not exist>) — the emulator's SnapshotScheduleNotFound message is 'No snapshot schedule found for schedule identifier <id>'.
2. Call ModifyCluster(ClusterIdentifier=<id>, ClusterType="triple-node") with no NodeType and no NumberOfNodes — the emulator answers InvalidParameterValue about the enum instead of InvalidParameterCombination 'No modifications were requested'.
3. CreateEventSubscription against a real topic, then ModifyEventSubscription(SubscriptionName=<name>, SnsTopicArn=<ARN of a topic that does not exist>) — the message diverges from 'Failed to create Subscription. Topic: <arn> not found.'
4. CreateClusterParameterGroup(ParameterGroupName='somegroup', ParameterGroupFamily='redshift-2.0', ...), then create it again with a name differing only in case — the ClusterParameterGroupAlreadyExists message does not match 'Parameter group <lower-case name> already exists'.
