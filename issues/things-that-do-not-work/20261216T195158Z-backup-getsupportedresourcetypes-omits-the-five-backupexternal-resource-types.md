Issue-Source: trace-sweep-divergence
Issue-Trace: backup-catalog-get-supported-resource-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-catalog-get-supported-resource-types
Issue-Shape-Id: com.amazonaws.backup#CryoControllerUserManager
Issue-Key: backup|GetSupportedResourceTypes|2xx->2xx|$.ResourceTypes[*]
Issue-Finder-Service: com.amazonaws.backup#CryoControllerUserManager
Issue-Trace-Services: com.amazonaws.backup#CryoControllerUserManager
Issue-Commit: 8b2425fb9ce56669dfcc40aefb51b1699ae096aa

# backup GetSupportedResourceTypes omits the five BackupExternal-* resource types from its list

> _Note: this issue was identified against the code base at commit `8b2425fb9ce56669dfcc40aefb51b1699ae096aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSupportedResourceTypes

## Description
Cause 1 of 1: the resource-type catalog GetSupportedResourceTypes serves is short by the whole BackupExternal family.
AWS: Smithy — GetSupportedResourceTypes is GET /supported-resource-types with empty input and a single output member ResourceTypes (a list of ResourceType, pattern ^[a-zA-Z0-9\-\_\.]{1,50}$); the model enumerates no values, so the contents are recorded behavior only. The recording shows AWS answering HTTP 200 with a list that includes, after the long-standing native types, the five externally-backed types 'BackupExternal-MSSQL_DATABASE', 'BackupExternal-NAS_FILESYSTEM', 'BackupExternal-ORACLEDB_DATABASE', 'BackupExternal-SERVER_FILESYSTEM' and 'BackupExternal-VMWARE_VM'. These are fixed tokens, not per-run values: nothing in them is derived from the request, the account or the clock.
Emulator: answers HTTP 200 — the status and the envelope are right — but the list ends five entries early: positions $.ResourceTypes[19] through $.ResourceTypes[23] are absent, so every BackupExternal-* token is missing while the native entries that precede them match.
Why: GetSupportedResourceTypes is the discovery call a client makes to decide what it may back up and restore. A client that drives its resource-type selection, validation or UI from this list concludes Backup supports none of the externally-backed resource types, and skips or rejects work AWS would accept; a test that asserts an external type is advertised fails against the emulator for a reason that has nothing to do with the code under test.
Fix: the GetSupportedResourceTypes handler's response construction in the backup crate — the static resource-type list it serves must be extended with the five BackupExternal-* tokens, kept in the same order the recording shows (appended after the native types, so the existing indices are unchanged).
Traces: backup-catalog-get-supported-resource-types#task#1.

No open backup issue covers this: the existing entries concern BackupSearch refusal fidelity, GetBackupPlan's post-delete 200, backup__events delivery, the unimplemented CreateLegalHold / CreateTieringConfiguration / TagResource stubs, CloudFormation's missing AWS::Backup::LegalHold registration, and the separate backup-gateway crate.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false):

fixture backup-catalog-get-supported-resource-types, step task#1, operation GetSupportedResourceTypes, verdict mismatch, expected status 200 / actual status 200:
  $.ResourceTypes[19]: missing (expected 'BackupExternal-MSSQL_DATABASE', got None)
  $.ResourceTypes[20]: missing (expected 'BackupExternal-NAS_FILESYSTEM', got None)
  $.ResourceTypes[21]: missing (expected 'BackupExternal-ORACLEDB_DATABASE', got None)
  $.ResourceTypes[22]: missing (expected 'BackupExternal-SERVER_FILESYSTEM', got None)
  $.ResourceTypes[23]: missing (expected 'BackupExternal-VMWARE_VM', got None)

No other path of the response diverged: indices 0..18 matched, so the list is truncated rather than reordered or mis-serialized.

Model evidence (services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json): GetSupportedResourceTypes — input Unit, output GetSupportedResourceTypesOutput { ResourceTypes: list<ResourceType> }, http GET /supported-resource-types code 200, only error ServiceUnavailableException (HTTP 500). ResourceTypes.member targets ResourceType with pattern ^[a-zA-Z0-9\-\_\.]{1,50}$ and no enumerated value set, which is why the expected tokens come from the recording.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Replay fixture backup-catalog-get-supported-resource-types step task#1 — call GetSupportedResourceTypes (GET /supported-resource-types) with no input.
4. Compare the ResourceTypes list against the recorded response: expect it to contain 'BackupExternal-MSSQL_DATABASE', 'BackupExternal-NAS_FILESYSTEM', 'BackupExternal-ORACLEDB_DATABASE', 'BackupExternal-SERVER_FILESYSTEM' and 'BackupExternal-VMWARE_VM' at positions 19-23; observe HTTP 200 with a list that stops at index 18 and contains none of the five.
