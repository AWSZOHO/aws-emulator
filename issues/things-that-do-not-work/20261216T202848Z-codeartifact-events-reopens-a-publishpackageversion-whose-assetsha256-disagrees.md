Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__events.publish-with-wrong-asset-digest-rejected-and-emits-no-event
Issue-Key: codeartifact__events.publish-with-wrong-asset-digest-rejected-and-emits-no-event|run#28|AssertionError|assert got == ("ValidationException",
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# codeartifact__events: REOPENS — a PublishPackageVersion whose assetSHA256 disagrees with the body is still refused 403 SignatureDoesNotMatch instead of ValidationException naming both hashes

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishPackageVersion

## Description
REOPENS 20261031T213622Z-codeartifact-data-plane-refusals-diverge-digest-mismatch-answered.md: its fix left the call refused.

Cause 1 of 1: publishing an asset whose declared assetSHA256 does not match the body is still answered by SigV4 payload verification instead of CodeArtifact's own validation.

AWS: recorded behavior only for the sentence (the model classifies ValidationException as a 400 client error). AWS refuses with ValidationException and the fixed text 'The provided content hashes do not match the calculated content hashes. Hash algorithm ' + the algorithm name in single quotes + ', Expected hash ' + the assetSHA256 the request declared, in single quotes + ', Actual hash ' + the SHA-256 the service computed over the body, in single quotes. For the SHA-256 publish path the algorithm part is 'SHA-256'. The refused publish leaves no version behind (ListPackageVersions does not list it) and emits no state-change event; publishing the same bytes with the true digest afterwards is accepted and produces the version's Created event.

Emulator: the call is refused with code 'SignatureDoesNotMatch' and message 'The request signature does not match' — a request-signing error, not a content-hash validation error, with neither the declared nor the computed hash in it.

Why: a client that declares a digest and handles ValidationException to re-read/re-hash its payload instead sees an authentication failure, which SDK retry/credential-refresh logic treats as a signing problem; the two hashes it needs to diagnose the mismatch are absent.

Fix: the PublishPackageVersion handler's content-hash validation must run as request validation (and render AWS's message) rather than letting SigV4 payload verification refuse the request.

Other open issues naming the same refusal that do NOT carry this check's replay key: 20261103T235912Z-codeartifact-reopens-publishpackageversion-with-a-mismatched-assetsha256-is-still.md, 20261101T084500Z-codeartifact-publishpackageversion-digest-mismatch-refused-as-signaturedoesnotmatch.md and 20261119T162524Z-codeartifact-wire-envelopes-diverge-digest-mismatch-publish-refused.md.

Traces: the failing check below.

## Evidence
Expected: ('ValidationException', "The provided content hashes do not match the calculated content hashes. Hash algorithm 'SHA-256', Expected hash '<declared sha256>', Actual hash '<computed sha256>'").
Actual: AssertionError: the mismatched publish was refused with ('SignatureDoesNotMatch', 'The request signature does not match').

## Steps to Reproduce
1. Create a CodeArtifact domain and repository and subscribe a queue to the package-version state-change rule.
2. Call PublishPackageVersion (format generic) with assetContent = some bytes and assetSHA256 = the digest of DIFFERENT bytes.
3. Observe the refusal code/message; then publish the same bytes with the true digest and confirm the version appears with its Created event.
