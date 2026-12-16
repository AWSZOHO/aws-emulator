Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__imagebuilder__sns.infrastructure-configuration-sns-topic-follows-updates
Issue-Key: iam__imagebuilder__sns.infrastructure-configuration-sns-topic-follows-updates|_refusal#25|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.imagebuilder#imagebuilder com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 5bb5502baf03550ecd95f4361fedceeb9c6071fd

# iam__imagebuilder__sns: UpdateInfrastructureConfiguration accepts an snsTopicArn for a topic that does not exist and overwrites the stored topic

> _Note: this issue was identified against the code base at commit `5bb5502baf03550ecd95f4361fedceeb9c6071fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateInfrastructureConfiguration

## Description
Cause 1 of 1: UpdateInfrastructureConfiguration performs no existence check on snsTopicArn.
AWS: snsTopicArn is modeled with pattern ^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$ (Smithy: UpdateInfrastructureConfiguration.snsTopicArn), and Image Builder resolves the topic in SNS before accepting the update. A well-formed ARN for a topic that was never created is refused with HTTP 400 `InvalidParameterValueException` and the message "The value supplied for parameter 'snsTopicArn' is not valid. Topic does not exist" — the whole message is fixed text for this error class, with only the member name 'snsTopicArn' taken from the offending member (recorded behavior only: the operation's modeled error list does not name this error). The refused update is a no-op: GetInfrastructureConfiguration still reports the previously set topic.
Emulator: answers HTTP 200 with requestId/clientToken/infrastructureConfigurationArn (replay quotes the 200 body) and stores the nonexistent topic.
Why: a client that mistypes or deletes a topic gets an infrastructure configuration the emulator reports as healthy while no build notification can ever be delivered, and the InvalidParameterValueException it would handle never arrives; worse, the accepted write replaces a working topic with a dead one.
Fix: UpdateInfrastructureConfiguration's validation in its handler — the cross-service existence read of the sns topic, minted as a refusal before the stored configuration is written (CreateInfrastructureConfiguration needs the same check from the same place).
Traces: iam__imagebuilder__sns.infrastructure-configuration-sns-topic-follows-updates.

## Evidence
Expected: ('InvalidParameterValueException', "The value supplied for parameter 'snsTopicArn' is not valid. Topic does not exist"), and the stored snsTopicArn unchanged. Actual: HTTP 200 {'requestId': ..., 'clientToken': ..., 'infrastructureConfigurationArn': 'arn:aws:imagebuilder:us-west-2:<account>:infrastructure-configuration/<name>'} — AssertionError "the request was expected to be refused but succeeded".

## Steps to Reproduce
Replay iam__imagebuilder__sns.infrastructure-configuration-sns-topic-follows-updates: create two SNS topics and an instance profile, CreateInfrastructureConfiguration with the first topic, UpdateInfrastructureConfiguration to the second (ok), then UpdateInfrastructureConfiguration naming arn:aws:sns:<region>:<account>:<name>-never which was never created.
