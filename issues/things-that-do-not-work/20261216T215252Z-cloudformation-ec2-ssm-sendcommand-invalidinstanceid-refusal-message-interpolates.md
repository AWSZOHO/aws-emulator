Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__ssm.cli-script-ssm-command-denied-without-iam-role-negative cloudformation__ec2__ssm.sdk-ssm-run-command-timeout-on-stopped-ec2-negative
Issue-Key: cloudformation__ec2__ssm.cli-script-ssm-command-denied-without-iam-role-negative|run#23|AssertionError|assert message == "Instances not in a valid state for account", (
Issue-Key: cloudformation__ec2__ssm.sdk-ssm-run-command-timeout-on-stopped-ec2-negative|run#18|AssertionError|assert error_message == (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__ec2__ssm: SendCommand InvalidInstanceId refusal message interpolates the instance ids and account

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: SendCommand's InvalidInstanceId refusal message is not AWS's fixed text.
AWS: recorded behavior only (the Smithy model types InvalidInstanceId as a client error without a message template). In every recording, SendCommand naming an instance SSM cannot manage — one whose instance profile grants no SSM access, or one that is stopped — is refused HTTP 400, code InvalidInstanceId, message exactly "Instances not in a valid state for account". The whole message is fixed text: no instance-id list and no account id.
Emulator: answers InvalidInstanceId with "Instances [[<instance-id>]] not in a valid state for account <account-id>", interpolating the requested instance ids and the caller's account.
Why: a CLI/SDK script that asserts on or displays the documented refusal reason after a CloudFormation-provisioned instance fails to register sees a message AWS never emits, and the refusal leaks the request's ids and the account.
Fix: the SendCommand handler's instance-resolution refusal path (the same defect reported for the ssm and ec2__ssm checks in this sweep).
Traces: cloudformation__ec2__ssm.cli-script-ssm-command-denied-without-iam-role-negative, cloudformation__ec2__ssm.sdk-ssm-run-command-timeout-on-stopped-ec2-negative.

## Evidence
AssertionError: unexpected InvalidInstanceId message: 'Instances [[i-02973d03fca1b85a8]] not in a valid state for account 000000000000' (and 'Instances [[i-02590816953ec4b11]] not in a valid state for account 000000000000'). Expected code InvalidInstanceId with message 'Instances not in a valid state for account'.

## Steps to Reproduce
Deploy a stack that creates an EC2 instance with no SSM-capable instance profile (or stop a registered instance), then call ssm.send_command(DocumentName='AWS-RunShellScript', InstanceIds=[<that instance>], Parameters={'commands':['echo x']}) and read Error.Code/Error.Message. Re-run the two checks in trace_ids.
