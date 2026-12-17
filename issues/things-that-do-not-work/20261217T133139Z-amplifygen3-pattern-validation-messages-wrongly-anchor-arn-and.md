Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-branch-refusals-in-own-environment
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-branch-refusals-in-own-environment amplifygen3-get-api-key-unknown-branch-refusals amplifygen3-restore-window-unknown-branch amplifygen3-revoke-api-key-unknown-branch-refusals amplifygen3-domain-association-unknown-app-refusals amplifygen3-domain-connect-url-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|RestoreBranch|4xx->4xx|$.message
Issue-Key: amplifygen3|GetApiKey|4xx->4xx|$.message
Issue-Key: amplifygen3|GetRestoreWindow|4xx->4xx|$.message
Issue-Key: amplifygen3|RevokeApiKey|4xx->4xx|$.message
Issue-Key: amplifygen3|CreateDomainAssociation|4xx->4xx|$.message
Issue-Key: amplifygen3|GetDomainAssociation|4xx->4xx|$.message
Issue-Key: amplifygen3|UpdateDomainAssociation|4xx->4xx|$.message
Issue-Key: amplifygen3|GetDomainConnectUrl|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 pattern validation messages wrongly anchor ARN and domain regexes

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RestoreBranch

## Description
The ValidationException message the emulator emits for an @pattern violation interpolates the modeled regex VERBATIM, including its leading `^` and trailing `$`. AWS renders the same pattern with those two anchors removed. HTTP status (400) and error code (ValidationException) are correct in every cause below; the divergence is the trailing pattern token of the message, on 8 distinct members/operations reached by this bundle.

The message template AWS uses for a single @pattern violation is:
  "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"
Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: <value> is the rejected member value taken from the request, <memberPath> is the lowerCamel input path of the offending member, and <pattern> is that member's modeled @pattern rendered WITHOUT `^`/`$`. The literal ARNs, domains and app names in the recordings only FILL <value> and are not part of the requirement.

Note: an open issue, 20261216T210043Z-amplifygen3-validationexception-for-a-pattern-violation-echoes-the-regex.md, reports the same anchor-rendering fault for PutIdentityProviderConfig OidcConfig.IssuerUrl from the behavioral suite. It does NOT carry the replay keys for any of the wire causes below, so they are filed here.

Cause 1 of 8 - RestoreBranch, branchArn (fixture amplifygen3-branch-refusals-in-own-environment, step task#10).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - shape BranchArn, @length 1..512, @pattern "^arn:(aws|aws-cn|aws-us-gov):amplifygen3:[a-z0-9-]+:[0-9]{12}:app/[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?/environment/[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?/branch/[a-z0-9]([a-z0-9-]*[a-z0-9])?$"; operation models ValidationException (HTTP 400). Recorded response: 400 with the pattern emitted unanchored (no leading `^`, no trailing `$`).
Emulator: 400 with the pattern emitted anchored - "...regular expression pattern: ^arn:(aws|aws-cn|aws-us-gov):amplifygen3:...branch/[a-z0-9]([a-z0-9-]*[a-z0-9])?$".

Cause 2 of 8 - GetApiKey, branchArn (fixture amplifygen3-get-api-key-unknown-branch-refusals, step task#4). Same BranchArn @pattern; AWS emits it unanchored, emulator emits `^...$`.

Cause 3 of 8 - GetRestoreWindow, branchArn (fixture amplifygen3-restore-window-unknown-branch, step task#2). Same BranchArn @pattern; AWS unanchored, emulator `^...$`.

Cause 4 of 8 - RevokeApiKey, branchArn (fixture amplifygen3-revoke-api-key-unknown-branch-refusals, step task#3). Same BranchArn @pattern; AWS unanchored, emulator `^...$`.

Cause 5 of 8 - CreateDomainAssociation, domainName (fixture amplifygen3-branch-refusals-in-own-environment, step task#11).
AWS: the domain-name label is constrained by @pattern "^([a-z0-9]([a-z0-9-]*[a-z0-9])?\\.){1,31}[a-z]{2,}$" (recorded behavior for the unanchored rendering). AWS emits "...regular expression pattern: ([a-z0-9]([a-z0-9-]*[a-z0-9])?\\.){1,31}[a-z]{2,}".
Emulator: emits the same pattern wrapped in `^`/`$`.

Cause 6 of 8 - GetDomainAssociation, domainName (fixture amplifygen3-domain-association-unknown-app-refusals, step task#2). Same domain-name @pattern; AWS unanchored, emulator `^...$`.

Cause 7 of 8 - UpdateDomainAssociation, routing.redirect.targetUrl (fixture amplifygen3-domain-association-unknown-app-refusals, step task#6). @pattern "^https://.*$"; AWS emits "...regular expression pattern: https://.*", emulator emits "^https://.*$".

Cause 8 of 8 - GetDomainConnectUrl, domainName (fixture amplifygen3-domain-connect-url-refusals, step task#2). Same domain-name @pattern; AWS unanchored, emulator `^...$`.

Why: a client that matches on AWS's constraint message, or that re-uses the echoed pattern to re-validate input locally (a common SDK-wrapper and test-fixture pattern), receives a regex string AWS never emits. `^`/`$` are harmless to a regex engine but the literal message text does not compare equal, so message assertions and error-classification rules keyed on it fail against the emulator.

Fix: the shared request-validation stage that formats constraint violations into the ValidationException message - the deserialize -> validate -> handle walk that refuses modeled constraints before the operation handler runs - not any individual handler. Strip exactly one leading `^` and one trailing `$` from the modeled @pattern when interpolating it into "Member must satisfy regular expression pattern: <pattern>". Because the rendering is centralized, all 8 causes close together, but each must be re-replayed.

Traces: amplifygen3-branch-refusals-in-own-environment#task#10 and #task#11; amplifygen3-get-api-key-unknown-branch-refusals#task#4; amplifygen3-restore-window-unknown-branch#task#2 (and #task#3); amplifygen3-revoke-api-key-unknown-branch-refusals#task#3; amplifygen3-domain-association-unknown-app-refusals#task#2 and #task#6; amplifygen3-domain-connect-url-refusals#task#2 (and #task#3).

## Evidence
Replay verdict: mismatch on all 8 clusters; expected_status == actual_status == 400 throughout, so only $.message diverges.

Cause 1 (RestoreBranch, amplifygen3-branch-refusals-in-own-environment#task#10):
  expected: "1 validation error detected: Value 'arn:aws:amplifygen3:us-west-2:000000000000:app/<app>/environment/preview/branch/Upper_Case_Branch' at 'branchArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws|aws-cn|aws-us-gov):amplifygen3:[a-z0-9-]+:[0-9]{12}:app/[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?/environment/[a-zA-Z0-9]([a-zA-Z0-9_-]*[a-zA-Z0-9])?/branch/[a-z0-9]([a-z0-9-]*[a-z0-9])?"
  actual:   identical except the pattern is "^arn:(aws|...)...branch/[a-z0-9]([a-z0-9-]*[a-z0-9])?$"

Cause 2 (GetApiKey, amplifygen3-get-api-key-unknown-branch-refusals#task#4): same BranchArn pattern, expected unanchored, actual `^...$`.
Cause 3 (GetRestoreWindow, amplifygen3-restore-window-unknown-branch#task#2): same, expected unanchored, actual `^...$`.
Cause 4 (RevokeApiKey, amplifygen3-revoke-api-key-unknown-branch-refusals#task#3): same, expected unanchored, actual `^...$`.
Cause 5 (CreateDomainAssociation, amplifygen3-branch-refusals-in-own-environment#task#11):
  expected pattern token: ([a-z0-9]([a-z0-9-]*[a-z0-9])?\.){1,31}[a-z]{2,}
  actual pattern token:   ^([a-z0-9]([a-z0-9-]*[a-z0-9])?\.){1,31}[a-z]{2,}$
Cause 6 (GetDomainAssociation, amplifygen3-domain-association-unknown-app-refusals#task#2): same expected/actual pair as cause 5.
Cause 7 (UpdateDomainAssociation, amplifygen3-domain-association-unknown-app-refusals#task#6):
  expected pattern token: https://.*
  actual pattern token:   ^https://.*$
  member path 'routing.redirect.targetUrl' is correct in both.
Cause 8 (GetDomainConnectUrl, amplifygen3-domain-connect-url-refusals#task#2): same expected/actual pair as cause 5.

Fixed vs variable: the fixed text is everything up to and including "Member must satisfy regular expression pattern: "; the quoted value, the member path and the pattern are variable. The region, 12-digit account and generated app name inside the quoted ARNs are per-run and are NOT part of the requirement - only the anchor characters on the pattern are.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: in fixture amplifygen3-branch-refusals-in-own-environment, at step task#10 call RestoreBranch with branchArn = 'arn:aws:amplifygen3:<region>:<account>:app/<app>/environment/preview/branch/Upper_Case_Branch' (upper-case branch segment violates BranchArn's @pattern). Read $.message from the 400 and compare its trailing pattern token to the recorded one.
3. Cause 2/3/4: same malformed-or-wrong-shape branchArn against GetApiKey (amplifygen3-get-api-key-unknown-branch-refusals#task#4), GetRestoreWindow (amplifygen3-restore-window-unknown-branch#task#2) and RevokeApiKey (amplifygen3-revoke-api-key-unknown-branch-refusals#task#3).
4. Cause 5/6/8: call CreateDomainAssociation / GetDomainAssociation / GetDomainConnectUrl with domainName = 'Not_A_Domain.example.com' (or 'Example.com'); the 400's pattern token is anchored.
5. Cause 7: call UpdateDomainAssociation with routing.redirect.targetUrl = 'http://example.com/'; the 400's pattern token is '^https://.*$' where AWS emits 'https://.*'.
6. In each case the status 400 and code ValidationException match; only the pattern token's `^`/`$` differ.
