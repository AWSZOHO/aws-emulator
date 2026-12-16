Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lexv2-models__sts.bot-alias-delete-under-a-policy-without-delete-resource-policy-grant-rejected iam__lexv2-models__sts.chatbot-designer-start-without-an-identity-grant-rejected
Issue-Key: iam__lexv2-models__sts.bot-alias-delete-under-a-policy-without-delete-resource-policy-grant-rejected|_denial#34|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: iam__lexv2-models__sts.chatbot-designer-start-without-an-identity-grant-rejected|run#27|AssertionError|assert designer == (
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# lexv2-models: DeleteBotAlias is served without the lex:DeleteResourcePolicy grant it requires, and StartBotRecommendation's missing-locale refusal is the wrong error class (2 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBotAlias

## Description
Cause 1 of 2 — DeleteBotAlias does not require (or does not evaluate) the second action AWS authorizes for it.
AWS: deleting a bot alias also removes the alias's resource policy, so the caller needs lex:DeleteResourcePolicy in addition to lex:DeleteBotAlias; a session whose policy grants only the delete action is refused with AccessDeniedException and the alias is left standing. Recorded behavior only (authorization is not expressed in the Smithy model).
Emulator: the call answers HTTP 202 with {'botAliasId': ..., 'botId': ..., 'botAliasStatus': 'Deleting'} and the deletion proceeds.
Why: the multi-action authorization of the delete path is absent, so a least-privilege policy a client validates against the emulator will be refused by AWS (and, the other way round, a principal AWS stops can delete aliases here).
Fix: the lexv2-models DeleteBotAlias handler — authorize lex:DeleteResourcePolicy alongside lex:DeleteBotAlias before mutating the alias.
Traces: iam__lexv2-models__sts.bot-alias-delete-under-a-policy-without-delete-resource-policy-grant-rejected

Cause 2 of 2 — StartBotRecommendation's missing-locale refusal uses the wrong code and drops the locale name.
AWS: when the caller is authorized but the bot has no locale with the localeId the request names, StartBotRecommendation is refused with PreconditionFailedException and the message "Failed to retrieve resource with name <localeId> since it does not exist" — fixed text with the requested localeId (here en_US) substituted in.
Emulator: ('ResourceNotFoundException', 'Failed to retrieve resource since it does not exist') — a different error class and a message that names no resource.
Why: a client branching on the error class (a precondition it can fix by creating the locale versus a resource that does not exist) branches wrongly, and the message does not say which locale is missing.
Fix: the lexv2-models StartBotRecommendation handler — the locale-existence precondition and its error mapping/message.
Traces: iam__lexv2-models__sts.chatbot-designer-start-without-an-identity-grant-rejected

## Evidence
- bot-alias-delete-under-a-policy-without-delete-resource-policy-grant-rejected: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'botAliasId': 'S68BJL7EMM', 'botId': 'IV0AYTRP35', 'botAliasStatus': 'Deleting'}
- chatbot-designer-start-without-an-identity-grant-rejected: AssertionError: a session granted the designer actions answered ('ResourceNotFoundException', 'Failed to retrieve resource since it does not exist'); expected ('PreconditionFailedException', 'Failed to retrieve resource with name en_US since it does not exist'). The no-grant and partial-grant halves of that check reached their expected AccessDeniedException refusals, so authorization for StartBotRecommendation itself works.

## Steps to Reproduce
Cause 1: create a bot and an alias; create a role whose inline policy allows lex:DeleteBotAlias but not lex:DeleteResourcePolicy; AssumeRole and call DeleteBotAlias — observe HTTP 202.
Cause 2: create a bot with NO locales; grant a role lex:StartBotRecommendation plus the Create/Delete Intent/Slot/SlotType actions; call StartBotRecommendation(botId, botVersion='DRAFT', localeId='en_US') — observe ResourceNotFoundException with the locale-less message.
