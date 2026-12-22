Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sts__wafv2.ai-security-guardrails-role-without-pass-role-rejected iam__sts__wafv2.ai-security-update-to-guardrails-role-without-pass-role-rejected
Issue-Key: iam__sts__wafv2.ai-security-guardrails-role-without-pass-role-rejected|_error#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iam__sts__wafv2.ai-security-update-to-guardrails-role-without-pass-role-rejected|_refused#27|AssertionError|raise AssertionError(f"the update was expected to be refused, but it returned {answer!r}")
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 8c0a7d5055ba539be81a5bcd8ce48565b3e6e259

# wafv2: a BedrockGuardrails RoleArn the caller may not pass is accepted — no iam:PassRole gate on CreateWebACL or UpdateWebACL

> _Note: this issue was identified against the code base at commit `8c0a7d5055ba539be81a5bcd8ce48565b3e6e259`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
The emulator now resolves the AWSManagedRulesAISecurityRuleSet managed rule group (the refusal reported by open issue 20261216T210048Z-iam-sts-wafv2-wafv2-createwebacl-refuses-a-managedrulegroupstatement-for-awsmanagedrulesaisecurityruleset-with.md no longer occurs on these two checks, so that issue's replay key no longer matches them), and both checks now get past the positive control and fail one step later: the iam:PassRole authorization gate on the role named in BedrockGuardrails is not applied at all. 2 causes, both in the wafv2 AI-security guardrails path.

Cause 1 of 2: CreateWebACL accepts a web ACL naming a guardrails role the caller has no iam:PassRole permission for.
AWS: a Rule whose Statement is a ManagedRuleGroupStatement for vendorName=AWS, name=AWSManagedRulesAISecurityRuleSet carries ManagedRuleGroupConfigs [{AWSManagedRulesAISecurityRuleSet: {BedrockGuardrails: {...}}}] (Smithy: AWSManagedRulesAISecurityRuleSet.BedrockGuardrails @required; BedrockGuardrails members Disable | ProtectRequestOnly | ProtectRequestAndResponse, exactly one). When the configuration is ProtectRequestOnly/ProtectRequestAndResponse it names a RoleArn, and WAF must verify the calling identity may pass that role to the service before storing it (https://docs.aws.amazon.com/waf/latest/developerguide/waf-ai-security-role.html). A caller holding only wafv2:CreateWebACL/GetWebACL/TagResource/ListWebACLs and no iam:PassRole is refused HTTP 400 AccessDeniedException with IAM's own PassRole sentence; recorded behavior for the exact wording. The message template is: fixed text "User: ", then the caller's session ARN (a value from the request's credentials, of the form arn:aws:sts::<account>:assumed-role/<role-name>/<session-name>), then fixed text " is not authorized to perform: iam:PassRole on resource: ", then the role ARN taken from BedrockGuardrails.ProtectRequestOnly.RoleArn in the request, then fixed text " because no identity-based policy allows the iam:PassRole action". Nothing is created: the ACL does not appear in ListWebACLs. The sibling {"Disable": {}} configuration names no role, so no PassRole check runs for it and it is accepted — that control passes in the emulator too.
Emulator: the identical CreateWebACL returns HTTP 200 with a Summary (Name/Id/Description/LockToken/ARN) for the unpassable role, so the ACL is created and stored with a role the caller was never authorized to pass. No AccessDeniedException is raised at any point.
Why: a client relying on AWS's behavior uses this gate as its privilege boundary — it is the only thing preventing a low-privilege wafv2 editor from attaching an arbitrary IAM role (and through it Bedrock guardrail invocation) to a web ACL. Against the emulator every privilege-escalation negative test passes silently, and a caller that expects AccessDeniedException instead gets a created resource it must now clean up.
Fix: the wafv2 CreateWebACL handler's validation/authorization step — before persisting the web ACL, authorize iam:PassRole for every RoleArn reached through Rules[].Statement.ManagedRuleGroupStatement.ManagedRuleGroupConfigs[].AWSManagedRulesAISecurityRuleSet.BedrockGuardrails (ProtectRequestOnly.RoleArn and ProtectRequestAndResponse.RoleArn) against the caller's identity policies, and refuse with AccessDeniedException carrying the sentence above, creating nothing.
Traces: iam__sts__wafv2.ai-security-guardrails-role-without-pass-role-rejected

Cause 2 of 2: UpdateWebACL accepts a switch to a guardrails role the caller may not pass, and rewrites the ACL.
AWS: the same iam:PassRole gate applies on update. An editor holding only wafv2:GetWebACL/wafv2:UpdateWebACL may rewrite the ACL as long as it names no role (BedrockGuardrails {"Disable": {}}), but an UpdateWebACL that switches the configuration to ProtectRequestOnly with a RoleArn it may not pass is refused HTTP 400 AccessDeniedException with the same message template as Cause 1 (fixed text as above; session ARN from the caller's credentials, role ARN from the request). The refusal is atomic: the ACL keeps its previous guardrails configuration AND its previous DefaultAction — none of the other members in the same UpdateWebACL body are applied. Granting iam:PassRole on exactly that role then admits the identical request. Recorded behavior for the wording.
Emulator: the refused update returns HTTP 200 with a NextLockToken, so the whole update is applied — guardrails become ProtectRequestOnly with the unpassable role and DefaultAction is changed along with it.
Why: besides the same privilege-boundary loss, a client that treats a refused update as a no-op reads back state the emulator has already mutated (the recorded behavior keeps DefaultAction at its pre-update value; the emulator overwrites it), so subsequent LockToken/state reasoning diverges.
Fix: the wafv2 UpdateWebACL handler's validation/authorization step — run the same iam:PassRole authorization over the guardrails RoleArns in the incoming Rules before any part of the update is committed, and refuse with AccessDeniedException leaving the stored web ACL untouched.
Traces: iam__sts__wafv2.ai-security-update-to-guardrails-role-without-pass-role-rejected

## Evidence
Cause 1 — iam__sts__wafv2.ai-security-guardrails-role-without-pass-role-rejected:
Expected: ClientError AccessDeniedException, Message "User: arn:aws:sts::<account>:assumed-role/<caller-role>/waf-caller is not authorized to perform: iam:PassRole on resource: <guardrails-role-arn> because no identity-based policy allows the iam:PassRole action", and the ACL absent from ListWebACLs.
Actual: AssertionError: expected a refusal, but the call succeeded: {'Summary': {'Name': 'sim2real-xsvc-aisec-on-...', 'Id': '...', 'Description': '', 'LockToken': '...', 'ARN': 'arn:aws:wafv2:<region>:<account>:regional/webacl/<name>/<id>'}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}. (The ids/names/timestamps in that body are per-run values, not part of the requirement; the divergence is 200+Summary instead of 400 AccessDeniedException.)

Cause 2 — iam__sts__wafv2.ai-security-update-to-guardrails-role-without-pass-role-rejected:
Expected: ClientError AccessDeniedException with the same PassRole sentence (session ARN arn:aws:sts::<account>:assumed-role/<editor-role>/acl-editor), and the ACL still reading back BedrockGuardrails {"Disable": {}} with DefaultAction {"Block": {}}.
Actual: AssertionError: the update was expected to be refused, but it returned {'NextLockToken': '...', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} — the update was applied.

In both checks the preceding positive control (a BedrockGuardrails {"Disable": {}} configuration, which names no role) was accepted, so the managed rule group itself now resolves; only the PassRole gate is missing.

## Steps to Reproduce
1. IAM: create a guardrails role trusted by wafv2.amazonaws.com with an inline policy allowing bedrock:InvokeGuardrailChecks; note its ARN <guardrails-role-arn>.
2. IAM: create a caller role trusted by the account root whose ONLY inline permissions are wafv2:CreateWebACL, wafv2:GetWebACL, wafv2:TagResource, wafv2:ListWebACLs (no iam:PassRole). STS: AssumeRole into it with RoleSessionName 'waf-caller'.
3. As that session, CreateWebACL(Scope='REGIONAL', DefaultAction={'Allow':{}}, Rules=[{Name:'ai-security', Priority:1, OverrideAction:{'None':{}}, Statement:{'ManagedRuleGroupStatement':{'VendorName':'AWS','Name':'AWSManagedRulesAISecurityRuleSet','ManagedRuleGroupConfigs':[{'AWSManagedRulesAISecurityRuleSet':{'BedrockGuardrails':{'Disable':{}}}}]}}, VisibilityConfig:{...}}], VisibilityConfig={...}) — accepted, as AWS does (control).
4. Repeat step 3 with BedrockGuardrails {'ProtectRequestOnly': {'RoleArn': '<guardrails-role-arn>'}} under a new name. Cause 1: the emulator answers 200 with a Summary; AWS answers 400 AccessDeniedException with the iam:PassRole sentence and creates nothing (ListWebACLs must not show the name).
5. For Cause 2: as the account, CreateWebACL a REGIONAL ACL whose single AI-security rule uses BedrockGuardrails {'Disable':{}}. Create an editor role whose only inline permissions are wafv2:GetWebACL and wafv2:UpdateWebACL, AssumeRole into it as 'acl-editor'.
6. As the editor session, UpdateWebACL(Name, Scope='REGIONAL', Id, LockToken, DefaultAction={'Block':{}}, Rules=<same rules with Disable>) — accepted (control).
7. As the editor session, UpdateWebACL with DefaultAction={'Allow':{}} and Rules switched to BedrockGuardrails {'ProtectRequestOnly':{'RoleArn':'<guardrails-role-arn>'}}. The emulator answers 200 with NextLockToken and applies the change; AWS answers 400 AccessDeniedException and GetWebACL still reports Disable with DefaultAction Block.
8. Grant iam:PassRole on exactly that role to the caller/editor and replay the identical request: it must then be accepted and the ACL must read back the ProtectRequestOnly configuration.
