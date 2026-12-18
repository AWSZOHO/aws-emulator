Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.deploy-configuration-set-cloudformation-behaves sesv2.dkim-selectors-chain-to-one-txt-per-minted-token-and-a-never-minted-token-is-nxdomain
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.deploy-configuration-set-cloudformation-behaves|_deploy_cfn#4|WaiterError|waiter.wait(StackName=stack_name, WaiterConfig={"Delay": 10, "MaxAttempts": 60})
Issue-Key: sesv2.dkim-selectors-chain-to-one-txt-per-minted-token-and-a-never-minted-token-is-nxdomain|_until#28|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# sesv2: an AWS::SES::ConfigurationSet stack always reaches ROLLBACK_COMPLETE, and the DKIM selector DNS scenario never reaches a verdict (2 causes)

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSet

## Description
This issue bundles 2 net-new causes; both must be closed before submitting.

Cause 1 of 2: a CloudFormation stack whose only resource is AWS::SES::ConfigurationSet never reaches CREATE_COMPLETE - it rolls back.
AWS: recorded behavior only (CloudFormation resource provisioning is not in the SESv2 Smithy model). A stack with a single AWS::SES::ConfigurationSet resource whose Properties are {Name: !Ref ConfigSetName, SendingOptions: {SendingEnabled: false}} reaches CREATE_COMPLETE; the configuration set then exists and GetConfigurationSet reports SendingOptions.SendingEnabled false, and a send through it behaves accordingly. The underlying SESv2 call is CreateConfigurationSet POST /v2/email/configuration-sets, which accepts SendingOptions and answers 200.
Emulator: the stack terminates in ROLLBACK_COMPLETE - the StackCreateComplete waiter matches 'ROLLBACK_COMPLETE' - so the configuration set is never created and nothing downstream of the deploy can be observed.
Why: a client that provisions SES through CloudFormation (the common path) cannot stand up a configuration set at all, and the rollback hides whatever the underlying refusal is.
Fix: the AWS::SES::ConfigurationSet resource provider's create path (the CloudFormation resource handler that maps the template's Name/SendingOptions onto CreateConfigurationSet) - the resource must reach CREATE_COMPLETE and leave the configuration set readable, with SendingOptions as declared.
Related but not covering: open issue 20261205T091552Z-cloudformation-sesv2-a-stack-whose-only-resource-is.md reports the same failure mode for AWS::SES::MultiRegionEndpoint and owns the cloudformation__sesv2 check; it names a different resource type and does not carry this check id.
Traces: sesv2.deploy-configuration-set-cloudformation-behaves.

Cause 2 of 2: the DKIM-selector DNS scenario never reaches a verdict - the check is cut off at the 60 s budget.
AWS: recorded behavior only. After CreateEmailIdentity on a domain, GetEmailIdentity returns DkimAttributes.Tokens (three tokens) with SigningHostedZone dkim.amazonses.com; each minted token resolves as exactly one CNAME/TXT record under <token>._domainkey.<domain>, and a selector token that was never minted answers NXDOMAIN (RCODE 3). Every one of those resolutions is answered by the emulator's own DNS plane.
Emulator: the check makes no progress at all inside the 60 s budget and is terminated ('Check timed out after 60.0s'), so no selector resolution or NXDOMAIN answer is ever produced. The identity reads (GetEmailIdentity with Tokens) that the scenario starts from are served, so the stall is in the DNS-resolution leg the emulator announces for DKIM.
Why: a client that publishes DKIM records by resolving the minted selectors - the documented verification flow - hangs instead of being answered, and the distinction between a minted selector and a never-minted one (NXDOMAIN) is unobservable.
Fix: the DKIM selector DNS plane - the per-token record set the identity's DkimAttributes advertise must be resolvable, and an unknown selector must be answered NXDOMAIN promptly rather than left unanswered.
Traces: sesv2.dkim-selectors-chain-to-one-txt-per-minted-token-and-a-never-minted-token-is-nxdomain.

## Resolution
Cause 1 is FIXED: `AWS::SES::ConfigurationSet` is now provisioned by `CreateConfigurationSet` of
the Amazon SES API v2 — the create whose members ARE that type's properties — so every option group
a template declares (`SendingOptions` among them) reaches the created set and the stack completes.
Cause 2 is BLOCKED on a core capability this repository does not have (no DNS wire is served, so no
resolver outside this process can ask anything) and is re-filed, with its replay key, as
`20261217T170000Z-sesv2-the-dkim-selector-dns-leg-is-unreachable-no-dns-wire-is-served.md` so it is
not recorded as working.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

Cause 1 - sesv2.deploy-configuration-set-cloudformation-behaves: botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: Waiter encountered a terminal failure state: For expression "Stacks[].StackStatus" we matched expected path: "ROLLBACK_COMPLETE" at least once. The template is AWSTemplateFormatVersion 2010-09-09 with a single resource ConfigSet of Type AWS::SES::ConfigurationSet, Properties {Name: !Ref ConfigSetName, SendingOptions: {SendingEnabled: false}}. Expected: StackStatus CREATE_COMPLETE and the configuration set readable with SendingOptions.SendingEnabled false.

Cause 2 - sesv2.dkim-selectors-chain-to-one-txt-per-minted-token-and-a-never-minted-token-is-nxdomain: Error: Check timed out after 60.0s. Expected: each of the three DkimAttributes.Tokens resolving to exactly one record under its selector and a never-minted selector answering RCODE 3 (NXDOMAIN), all within the budget.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay the check ids in trace_ids.
2. Cause 1: CreateStack with a template whose only resource is Type AWS::SES::ConfigurationSet, Properties {Name: <param>, SendingOptions: {SendingEnabled: false}} and wait on StackCreateComplete; expect CREATE_COMPLETE, then GetConfigurationSet(<param>) reporting SendingOptions {SendingEnabled: false}. The emulator reaches ROLLBACK_COMPLETE.
3. Cause 2: CreateEmailIdentity on a domain, read DkimAttributes.Tokens from GetEmailIdentity, then resolve <token>._domainkey.<domain> for each token (expect exactly one record per minted token) and for a token that was never minted (expect NXDOMAIN/RCODE 3). The emulator produces no answer and the check is killed at 60 s.
