Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sns.deploy-pending-email-subscription-rollback-completes-and-frees-topic-name cloudformation__sns.deploy-pending-email-subscription-stack-deletes-cleanly-with-its-topic cloudformation__sns.deploy-topic-fifotopic-change-on-a-custom-named-topic-rejected cloudformation__sns.deploy-topic-fifotopic-change-replaces-the-topic-with-a-fifo-one cloudformation__sns.deploy-topic-inline-policy-retargeted-to-a-missing-topic-rejected-and-stays-on-its-topic cloudformation__sns.deploy-topic-name-already-taken-rejected-and-the-owning-topic-survives-the-rollback
Issue-Key: cloudformation__sns.deploy-pending-email-subscription-rollback-completes-and-frees-topic-name|run#10|AssertionError|assert status == "ROLLBACK_COMPLETE", f"stack ended {status!r}: {rows!r}"
Issue-Key: cloudformation__sns.deploy-pending-email-subscription-stack-deletes-cleanly-with-its-topic|run#27|AssertionError|assert (status, events) == ("DELETE_COMPLETE", []), f"delete ended {status!r}: {events!r}"
Issue-Key: cloudformation__sns.deploy-topic-fifotopic-change-on-a-custom-named-topic-rejected|run#20|AssertionError|assert got == _TAKEN, f"the topic's UPDATE_FAILED handler reason is {got!r}, expected {_TAKEN!r}"
Issue-Key: cloudformation__sns.deploy-topic-fifotopic-change-replaces-the-topic-with-a-fifo-one|run#19|AssertionError|assert changes == [("Feed", "Modify", "True")], f"change set changes are {changes!r}"
Issue-Key: cloudformation__sns.deploy-topic-inline-policy-retargeted-to-a-missing-topic-rejected-and-stays-on-its-topic|run#18|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__sns.deploy-topic-name-already-taken-rejected-and-the-owning-topic-survives-the-rollback|_assert_refused#29|AssertionError|assert rows == want, f"validation rows {rows!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__sns: 6 net-new causes — pending email subscriptions break rollback and delete, FifoTopic changes are neither replacements nor name conflicts, a retargeted inline policy is not rolled back, and NAME_CONFLICT_VALIDATION never appears

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Six independent causes in CloudFormation's AWS::SNS::Topic / AWS::SNS::Subscription handling. They are distinct from the already-open cloudformation__sns issues (20261109T223435Z-..., 20261127T225047Z-..., 20261117T145304Z-...), none of which covers these paths.

Cause 1 of 6 — a stack holding a pending email subscription cannot roll back.
AWS: when a resource later in the stack fails, the rollback deletes the already-created AWS::SNS::Subscription (pending confirmation is a legal state to delete) and its topic, and the stack settles at ROLLBACK_COMPLETE.
Emulator: the stack settles at ROLLBACK_FAILED with the gate CREATE_FAILED and the Topic and Mail resources left CREATE_COMPLETE.
Why: a failed deploy leaves resources stranded and the stack in a state that needs manual intervention; the topic name is never freed, so a retry fails too.
Fix: the AWS::SNS::Subscription delete path used by stack rollback.
Traces: cloudformation__sns.deploy-pending-email-subscription-rollback-completes-and-frees-topic-name.

Cause 2 of 6 — deleting a stack with a pending email subscription fails.
AWS: DeleteStack on a stack whose AWS::SNS::Subscription is still PendingConfirmation deletes the subscription and the topic and settles at DELETE_COMPLETE with no failed resource events.
Emulator: the delete ends DELETE_FAILED with DELETE_FAILED events for both the topic's physical resource and the Mail subscription.
Why: the stack and its topic cannot be torn down, so a test or a CI namespace is permanently polluted.
Fix: the same AWS::SNS::Subscription delete path, in the DeleteStack flow.
Traces: cloudformation__sns.deploy-pending-email-subscription-stack-deletes-cleanly-with-its-topic.

Cause 3 of 6 — a FifoTopic change on a custom-named topic reports the wrong failure.
AWS: FifoTopic is a create-only property, so changing it replaces the topic; with a custom TopicName the replacement collides with the surviving original and the resource fails UPDATE_FAILED with the reason 'Topic creation failed because the topic already exists' and HandlerErrorCode AlreadyExists.
Emulator: the resource fails with 'Invalid parameter: FifoTopic: Modifying topic type is not supported (Service: Sns, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' and HandlerErrorCode InvalidRequest — it tries to modify in place rather than replace, so the name conflict is never reached. (Fixed text is the quoted reason; the request id and attempt count are per-run values.)
Emulator consequence: the handler error code a client branches on is InvalidRequest instead of AlreadyExists.
Why: a client that keys retry/remediation on AlreadyExists (rename the topic) sees a non-retryable InvalidRequest instead.
Fix: create-only property handling (replacement) for FifoTopic in the AWS::SNS::Topic resource handler.
Traces: cloudformation__sns.deploy-topic-fifotopic-change-on-a-custom-named-topic-rejected.

Cause 4 of 6 — a change set for a FifoTopic change reports Replacement False.
AWS: DescribeChangeSet for a template that flips FifoTopic reports the topic's change as Action=Modify with Replacement=True, because FifoTopic is create-only.
Emulator: reports Replacement 'False'.
Why: a reviewer gating a deploy on 'no replacements' approves a change that destroys and recreates the topic (losing its ARN and subscriptions).
Fix: the create-only property metadata driving Replacement in the change-set calculator for AWS::SNS::Topic.
Traces: cloudformation__sns.deploy-topic-fifotopic-change-replaces-the-topic-with-a-fifo-one.

Cause 5 of 6 — retargeting an inline topic policy to a missing topic is not rolled back.
AWS: an update that points an AWS::SNS::TopicInlinePolicy at a topic that does not exist fails the resource and the stack settles at UPDATE_ROLLBACK_COMPLETE with the policy still attached to its original topic.
Emulator: the update succeeds — the stack ends UPDATE_COMPLETE after UPDATE_COMPLETE/DELETE_COMPLETE events for the policy resource, so the grant is silently dropped instead of failing.
Why: a template error that AWS refuses is applied, leaving the original topic without the access policy the stack is supposed to guarantee.
Fix: target-existence validation in the AWS::SNS::TopicInlinePolicy update handler.
Traces: cloudformation__sns.deploy-topic-inline-policy-retargeted-to-a-missing-topic-rejected-and-stays-on-its-topic.

Cause 6 of 6 — a taken topic name produces no NAME_CONFLICT_VALIDATION row.
AWS: a stack whose AWS::SNS::Topic declares a TopicName already owned by another topic produces a validation row ('Topic', 'NAME_CONFLICT_VALIDATION', 'FAILED', 'FAIL', "Resource of type 'AWS::SNS::Topic' with identifier '<topic ARN>' already exists.", '/Resources/Topic') — the row's type, status, action, message template and property path are fixed, the ARN comes from the request — and the owning topic survives the rollback.
Emulator: no validation rows are produced at all.
Why: a client that reads the validation rows to tell a name conflict from any other create failure gets an empty list and cannot explain the rollback.
Fix: the name-conflict validation row emitted by the AWS::SNS::Topic create path during stack validation.
Traces: cloudformation__sns.deploy-topic-name-already-taken-rejected-and-the-owning-topic-survives-the-rollback.

## Evidence
Cause 1: "stack ended 'ROLLBACK_FAILED': [('Gate', 'CREATE_FAILED'), ('Topic', 'CREATE_COMPLETE'), ('Mail', 'CREATE_COMPLETE')]" — expected ROLLBACK_COMPLETE.
Cause 2: "delete ended 'DELETE_FAILED': [('sim2real-cfnmail-<id>', 'DELETE_FAILED'), ('Mail', 'DELETE_FAILED')]" — expected ('DELETE_COMPLETE', []).
Cause 3: UPDATE_FAILED reason ('Invalid parameter: FifoTopic: Modifying topic type is not supported (Service: Sns, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'InvalidRequest'); expected ('Topic creation failed because the topic already exists', 'AlreadyExists').
Cause 4: change set changes [('Feed', 'Modify', 'False')]; expected [('Feed', 'Modify', 'True')].
Cause 5: "update to a missing topic ended 'UPDATE_COMPLETE'" with Grant UPDATE_COMPLETE then DELETE_COMPLETE; expected UPDATE_ROLLBACK_COMPLETE.
Cause 6: validation rows []; expected [('Topic', 'NAME_CONFLICT_VALIDATION', 'FAILED', 'FAIL', "Resource of type 'AWS::SNS::Topic' with identifier 'arn:aws:sns:us-west-2:<account>:<name>' already exists.", '/Resources/Topic')].

## Steps to Reproduce
1. Deploy a stack with an AWS::SNS::Topic, an email AWS::SNS::Subscription and a resource that fails; observe ROLLBACK_FAILED.
2. Deploy the same stack successfully, then DeleteStack; observe DELETE_FAILED.
3. Deploy an AWS::SNS::Topic with an explicit TopicName, then update the template to set FifoTopic: true; read the UPDATE_FAILED reason and HandlerErrorCode.
4. CreateChangeSet for that same FifoTopic flip and read Changes[].ResourceChange.Replacement.
5. Deploy an AWS::SNS::TopicInlinePolicy on a topic, then update it to name a topic that does not exist.
6. Create a topic out of band, then deploy a stack declaring the same TopicName, and read the stack's validation rows.
