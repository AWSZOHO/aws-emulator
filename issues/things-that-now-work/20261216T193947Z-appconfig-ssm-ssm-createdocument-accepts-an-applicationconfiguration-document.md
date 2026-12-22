Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__ssm.application-configuration-document-without-a-schema-rejected
Issue-Key: appconfig__ssm.application-configuration-document-without-a-schema-rejected|_refusal#10|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.ssm#AmazonSSM
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__ssm: SSM CreateDocument accepts an ApplicationConfiguration document with no schema and records SchemaVersion as an empty string (1 cause)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDocument

## Description
One net-new root cause under `### appconfig__ssm`.

Cause 1 of 1: Systems Manager CreateDocument admits a DocumentType 'ApplicationConfiguration' document whose content declares no schema.
AWS: recorded behavior only — an ApplicationConfiguration document (the type AppConfig consumes as a configuration source) is refused at creation when its content carries no schema declaration; the recording grades that refusal, so no document is created.
Emulator: answers HTTP 200 with a full DocumentDescription — Status 'Creating', DocumentType 'ApplicationConfiguration', DocumentVersion '1', LatestVersion '1', DefaultVersion '1' — and, tellingly, `SchemaVersion: ''`: the handler stored a document whose schema version it could not derive instead of refusing it.
Why: AppConfig's SSM-document-backed configuration profiles are validated against the document's schema; a schemaless ApplicationConfiguration document is accepted here and then fails (or silently validates nothing) when AppConfig deploys it, moving an authoring error from CreateDocument to a later, unrelated call. A client rehearsing document authoring gets a false pass.
Fix: CreateDocument's validation for DocumentType 'ApplicationConfiguration' — require a schema in the document content and refuse the create otherwise; an empty `SchemaVersion` must never be persisted.
Traces: appconfig__ssm.application-configuration-document-without-a-schema-rejected.

## Evidence
"AssertionError: the call was expected to be refused but returned {'DocumentDescription': {'Hash': '<sha256>', 'HashType': 'Sha256', 'Name': '<document name>', 'Owner': '<account>', 'CreatedDate': <ts>, 'Status': 'Creating', 'DocumentVersion': '1', 'PlatformTypes': [], 'DocumentType': 'ApplicationConfiguration', 'SchemaVersion': '', 'LatestVersion': '1', 'DefaultVersion': '1', 'DocumentFormat': 'JSON', 'Tags': [...], 'CloudProviders': ['AWS']}, 'ResponseMetadata': {..., 'HTTPStatusCode': 200, ...}}"

The recorded AWS behavior is a refusal of CreateDocument; the emulator's 200 plus an empty SchemaVersion is the divergence. (The Hash, Name, Owner, CreatedDate and RequestId above are per-run values and are not part of the requirement.)

## Steps to Reproduce
1. Call SSM CreateDocument with DocumentType='ApplicationConfiguration', DocumentFormat='JSON' and content that declares no schema.
2. The call returns 200 with a DocumentDescription whose SchemaVersion is '' instead of being refused.
