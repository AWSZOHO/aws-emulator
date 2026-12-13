Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: license-manager.ruleset-create-retry-with-same-client-token-returns-same-ruleset
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|ListLicenseAssetRulesets|NotImplemented
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 821713bc4e4267253be5e49b494e1d1e96c44c13

# Implement license-manager ListLicenseAssetRulesets: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `821713bc4e4267253be5e49b494e1d1e96c44c13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLicenseAssetRulesets

## Description
`ListLicenseAssetRulesets` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/list_license_asset_rulesets.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListLicenseAssetRulesets` call, so each one unblocks only when `ListLicenseAssetRulesets` works: `license-manager.ruleset-create-retry-with-same-client-token-returns-same-ruleset`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/list_license_asset_rulesets.rs`. Replaying the corpus, the emulator refused the `ListLicenseAssetRulesets` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListLicenseAssetRulesets operation: operation ListLicenseAssetRulesets is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the license-manager emulator
Call ListLicenseAssetRulesets and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
