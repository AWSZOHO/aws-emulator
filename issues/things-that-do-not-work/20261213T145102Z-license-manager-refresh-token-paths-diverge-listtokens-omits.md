Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-refresh-token-lifecycle-for-own-license
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-refresh-token-lifecycle-for-own-license
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|ListTokens|2xx->2xx|$.Tokens[*].CreationTime
Issue-Key: license-manager|ListTokens|2xx->2xx|$.Tokens[*].RoleArns
Issue-Key: license-manager|CreateToken|4xx->4xx|$.Message
Issue-Key: license-manager|CreateToken|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: a13fedf07dec4c2ab30912a8b36f1289b1d8265c

# license-manager refresh-token paths diverge: ListTokens omits token fields and CreateToken refuses with the wrong error class (2 causes)

> _Note: this issue was identified against the code base at commit `a13fedf07dec4c2ab30912a8b36f1289b1d8265c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTokens

## Description
Two causes, one shared surface: the emulator's refresh-token path (CreateToken / ListTokens) does not reproduce License Manager's token representation on the read side, nor its refusal class on the write side. This issue bundles TWO causes — a fixer must close BOTH before submitting.

Cause 1 of 2 — ListTokens returns token entries missing CreationTime and RoleArns (fixture license-manager-refresh-token-lifecycle-for-own-license, step task#3; same cluster also at task#4 and task#8).
AWS: Smithy: ListTokens -> ListTokensResponse.Tokens targets TokenList of TokenData. TokenData models RoleArns (target ArnList, "Amazon Resource Names (ARN) of the roles included in the token"), so a token created with no RoleArns is serialized with RoleArns present as an EMPTY LIST, not omitted. TokenData in this repo's model declares no CreationTime member, so for that field this is recorded behavior only: the recording shows AWS returning every listed token with a CreationTime field populated (its value is a per-run timestamp and is not asserted — only presence is). Both are serialized on every token entry regardless of whether the caller supplied RoleArns.
Emulator: for the same listed token the emulator omits both keys entirely — $.Tokens[0].CreationTime is absent (expected present) and $.Tokens[0].RoleArns is absent (expected []). Status is 200 on both sides and the remaining token fields match.
Why: a client that reads token.RoleArns to decide which roles a refresh token may assume gets a null instead of an empty list and either NPEs or treats the token as unrepresentable; a client that sorts or ages tokens by CreationTime (the usual way to find the newest refresh token for a license) sees no creation time at all and cannot order or expire them.
Fix: the ListTokens output serializer and the token record in the license-manager token state — the state must stamp a creation time when CreateToken mints a token, and the serializer must emit RoleArns as an empty list rather than skipping an empty collection.
Traces: license-manager-refresh-token-lifecycle-for-own-license#task#3 (also #task#4, #task#8).

Cause 2 of 2 — CreateToken for a license ARN that names no license refuses with ResourceNotFoundException and emulator-authored text instead of AWS's ValidationException (fixture license-manager-refresh-token-lifecycle-for-own-license, step task#5).
AWS: Smithy: CreateToken.LicenseArn is @required, targets Arn (@length 0..2048, ARN @pattern ^arn:aws[a-zA-Z-]*:...$); the operation models both ValidationException (400) and ResourceNotFoundException (400). The recording shows AWS answering a well-formed license ARN that resolves to no license with HTTP 400, __type ValidationException and Message 'Invalid license arn: <license ARN>.' — fixed text 'Invalid license arn: ' followed by the request's LicenseArn verbatim and a trailing period. This matches the class License Manager uses elsewhere for the license/grant ARN family (see the open issue 20261210T052016Z-license-manager-refusals-carry-the-wrong-error-class.md, cause 2, where GetGrant has the same inversion; that issue does NOT cover CreateToken and the replay reports this cluster as unowned).
Emulator: HTTP 400 with __type 'ResourceNotFoundException' and Message 'Invalid value of licenseArn.' — the wrong modeled error class, and a sentence that names the wire member instead of echoing the rejected ARN.
Why: the two classes mean different things to a caller — ValidationException says the ARN itself is not acceptable input, ResourceNotFoundException says the license existed and is gone — so a tokenization workflow that retries or recreates the license on not-found loops on an ARN it should have fixed, and nothing can key off the code. The message also no longer tells the operator WHICH ARN was rejected.
Fix: CreateToken's handler validation / error mapping — resolve LicenseArn and raise ValidationException with AWS's sentence rendered from the request's LicenseArn, instead of mapping the failed lookup to ResourceNotFoundException.
Traces: license-manager-refresh-token-lifecycle-for-own-license#task#5.

In both causes the recorded ARNs, token ids and timestamps are that run's values; the requirement is the field's presence/shape and the fixed message text with its variable parts taken from the request and the emulator's own state.

## Evidence
Cause 1 — ListTokens (license-manager-refresh-token-lifecycle-for-own-license#task#3; cluster also covers #task#4 and #task#8), status 200 on both sides:
  expected $.Tokens[0].CreationTime = present (value not asserted — a per-run timestamp)
  actual   $.Tokens[0].CreationTime = missing (None)
  expected $.Tokens[0].RoleArns = []
  actual   $.Tokens[0].RoleArns = missing (None)
Replay divergence key: service=license-manager|ListTokens|status=200->200|keys=$.Tokens[0].CreationTime,$.Tokens[0].RoleArns

Cause 2 — CreateToken (license-manager-refresh-token-lifecycle-for-own-license#task#5), status 400 on both sides:
  expected $.__type = 'ValidationException', $.Message = 'Invalid license arn: <the request's license ARN>.'
  actual   $.__type = 'ResourceNotFoundException', $.Message = 'Invalid value of licenseArn.'
Replay divergence key: service=license-manager|CreateToken|status=400->400|keys=$.Message,$.__type
Fixed text of AWS's message: 'Invalid license arn: ' + the request's LicenseArn + '.'; the ARN is the only variable part.

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it.
2. Cause 1: CreateLicense, then CreateToken against that license ARN supplying NO RoleArns, then call ListTokens (filtered to that license or unfiltered). Inspect Tokens[0]: the emulator omits CreationTime and RoleArns; AWS returns CreationTime populated and RoleArns as an empty list.
3. Cause 2: call CreateToken with LicenseArn='arn:aws:license-manager::<account>:license:l-<32 hex>' for a license that was never created (a well-formed ARN resolving to nothing) and a valid ClientToken. Emulator: 400 ResourceNotFoundException 'Invalid value of licenseArn.'; AWS: 400 ValidationException 'Invalid license arn: <that ARN>.'.
4. Re-replay fixture license-manager-refresh-token-lifecycle-for-own-license, steps task#3 (plus task#4, task#8) for cause 1 and step task#5 for cause 2.
