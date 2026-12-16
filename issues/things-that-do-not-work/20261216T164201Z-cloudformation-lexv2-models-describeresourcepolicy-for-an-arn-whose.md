Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lexv2-models.deploy-lex-resource-policy-moved-to-unknown-bot-rejected-keeping-the-original
Issue-Key: cloudformation__lexv2-models.deploy-lex-resource-policy-moved-to-unknown-bot-rejected-keeping-the-original|run#29|AssertionError|assert got == ("ResourceNotFoundException",
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: de4ea70896ebb545f703251bcb214c8f5c376fe3

# cloudformation__lexv2-models: DescribeResourcePolicy for an ARN whose bot does not exist answers the "no policy" sentence instead of the "resource doesn't exist" one

> _Note: this issue was identified against the code base at commit `de4ea70896ebb545f703251bcb214c8f5c376fe3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeResourcePolicy

## Description
Cause 1 of 1: DescribeResourcePolicy distinguishes two not-found conditions by message, and the emulator emits the wrong one of the two fixed sentences when the named resource itself does not exist.
AWS: Smithy lexmodelsv2 DescribeResourcePolicy is GET /policy/{resourceArn} (success 200) with ResourceNotFoundException (404) as its only not-found error. The sentence distinguishes the two cases: when the resource named by resourceArn does not exist at all, the message is "A resource policy can't be retrieved because resource <resourceArn> doesn't exist. Create the resource before creating a policy for it."; the sentence "There is no policy for resourceArn <resourceArn>. Create a resource-based policy and try your request again." is reserved for a resource that does exist but carries no policy. In both the only variable part is the resourceArn taken from the request.
Emulator: the status (404) and the error class (ResourceNotFoundException) are right, but for a bot ARN whose ten-character bot id was never created the emulator answers the no-policy sentence — "There is no policy for resourceArn arn:aws:lex:<region>:<account>:bot/<botId>. Create a resource-based policy and try your request again." — where AWS answers the resource-doesn't-exist sentence. The region, account and bot id are per-run values filling the template; the divergence is which fixed sentence is emitted.
Why: the two sentences carry different remediations ("Create the resource" vs "Create a resource-based policy"), so a caller that surfaces or branches on the service's wording is told to create a policy for a resource that does not exist and retries a request that can never succeed. In this trace it also hides the real outcome of a CloudFormation update that re-pointed AWS::Lex::ResourcePolicy at an unknown bot: the post-rollback probe cannot tell "bot absent" from "bot present, policy absent".
Fix: the not-found branch of the DescribeResourcePolicy handler in the lexmodelsv2 crate — check resource existence before policy existence and emit the matching fixed sentence.
Traces: cloudformation__lexv2-models.deploy-lex-resource-policy-moved-to-unknown-bot-rejected-keeping-the-original.

Relation to open issues: open issue 20261214T111350Z-lexv2-models-resource-policy-state-and-refusal-fidelity.md describes the same wording swap as its Cause 4, but it is filed against service lexv2-models from the wire corpus and does not carry this behavioral check's replay key (the suite does not mark this check as OWNED by it). If that issue's Cause 4 is fixed, re-replaying this check confirms the CloudFormation-side path too; it is filed here so the behavioral check is not left unowned.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator; the check is not marked ALREADY FILED or OWNED.

[mismatch] cloudformation__lexv2-models.deploy-lex-resource-policy-moved-to-unknown-bot-rejected-keeping-the-original: "AssertionError: the unknown bot's policy read answered ('ResourceNotFoundException', 'There is no policy for resourceArn arn:aws:lex:us-west-2:000000000000:bot/ZZZZZZZZZZ. Create a resource-based policy and try your request again.')". The assertion is `got == ("ResourceNotFoundException", f"A resource policy can't be retrieved because resource {unknown_arn} doesn't exist. Create the resource before creating a policy for it.")`. The error code and status match; only the sentence diverges. ZZZZZZZZZZ is the check's shape-valid bot id for which no CreateBot was ever issued (ten upper-case letters/digits), and the region/account in the ARN are this environment's values.

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model): DescribeResourcePolicy GET /policy/{resourceArn}, success 200 with resourceArn/policy/revisionId, errors ResourceNotFoundException(404), ThrottlingException(429), InternalServerException(500).

## Steps to Reproduce
1. Call DescribeResourcePolicy(resourceArn="arn:aws:lex:<region>:<account>:bot/<ten-character bot id that was never created>"). Expect HTTP 404 ResourceNotFoundException with message "A resource policy can't be retrieved because resource <that arn> doesn't exist. Create the resource before creating a policy for it." (emulator: 404 ResourceNotFoundException with "There is no policy for resourceArn <that arn>. Create a resource-based policy and try your request again."). 2. Contrast: CreateBot a real bot, do not create any policy for it, and DescribeResourcePolicy on its ARN — that case is the one whose message is "There is no policy for resourceArn ...". In the full trace the unknown-bot read is taken after a CloudFormation update that moved AWS::Lex::ResourcePolicy onto the unknown bot was rejected and rolled back, leaving the original policy intact.
