Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.put-agent-upgrade-settings-end-hour-24-rejected
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.put-agent-upgrade-settings-end-hour-24-rejected|run#6|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 6992f90482b7d1e8585d3a9d9c6a644a843d1bc9

# backup-external PutAgentUpgradeSettings range-violation message echoes the rejected value ('24') that AWS omits

> _Note: this issue was identified against the code base at commit `6992f90482b7d1e8585d3a9d9c6a644a843d1bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAgentUpgradeSettings

## Description
ONE cause (Cause 1 of 1), grounded in behavioral check backup-external.put-agent-upgrade-settings-end-hour-24-rejected.

Cause 1 of 1: PutAgentUpgradeSettings refuses an out-of-range EndHourUtc with the correct status (400) and the correct error code (ValidationException), but the ValidationException `message` interpolates the rejected value, which AWS's text for this constraint class does not contain.

AWS:      Smithy (services/service-com-amazonaws-backupexternal-backupexternal/smithy-model/com-amazonaws-backupexternal-backupexternal.json): PutAgentUpgradeSettingsInput.EndHourUtc targets HourOfDayUtc with @range min 0 max 23 (StartHourUtc is the same shape); modeled error ValidationException, httpError 400. The recorded AWS refusal body for a @range violation on this service is the fixed text "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>" — the ONLY variable parts are the member name as the wire spells it (lowerCamel, here `endHourUtc`) and the bound taken from the model (here 23). The request's rejected value is not part of the template. For EndHourUtc the expected message is therefore exactly: "1 validation error detected: Value at 'endHourUtc' failed to satisfy constraint: Member must have value less than or equal to 23".

Emulator: answers 400/ValidationException with "1 validation error detected: Value '24' at 'endHourUtc' failed to satisfy constraint: Member must have value less than or equal to 23" — an extra "Value '<submitted value>' " segment spliced in after "Value". ('24' is this check's fill-in; the defect is that ANY submitted value appears at all.)

Why:      A client that classifies a refused agent-upgrade window by matching AWS's documented refusal text never matches, so a bad window is reported as an unknown/unclassified validation error rather than the specific out-of-range hour; and the error body is made to reflect request data back, which AWS keeps out of this message class.

Fix:      The shared constraint-violation message renderer used by this service's centralized deserialize->validate step (the @range branch) — the same renderer that serves every PutAgentUpgradeSettings/HourOfDayUtc rejection — must emit the clause without the "Value '<value>' " interpolation. Related open issues report the identical interpolation fault on other members and carry none of this check's replay key: 20261217T051028Z-backup-external-validationexception-messages-echo-rejected-values-anchor.md (wire corpus, @range on maxResults/projectionYears, @pattern and enum branches) and 20261216T194918Z-backup-external-createappliance-omits-image-skips-role-idempotency.md (cause 2, CreateAppliance/ListAppliances members). Neither is replayed by this behavioral check, so this is filed separately; a fixer closing them should re-replay this check too.

Traces:   behavioral check backup-external.put-agent-upgrade-settings-end-hour-24-rejected (the check also asserts the refused update leaves the stored window unchanged and that a 2-23 window then stores; those assertions were never reached because the message assertion failed first).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the booted emulator: 2/22 passed; this check is reported as [mismatch] under '### backup-external'.

check_backup_external_put_agent_upgrade_settings_end_hour_24_rejected.py line 184:
  AssertionError: an EndHourUtc of 24 was refused with ('ValidationException', "1 validation error detected: Value '24' at 'endHourUtc' failed to satisfy constraint: Member must have value less than or equal to 23")

Expected (code, message):
  ("ValidationException",
   "1 validation error detected: Value at 'endHourUtc' failed to satisfy constraint: Member must have value less than or equal to 23")
Actual (code, message):
  ("ValidationException",
   "1 validation error detected: Value '24' at 'endHourUtc' failed to satisfy constraint: Member must have value less than or equal to 23")

HTTP status (400) and error code (ValidationException) match; the only divergent field is the message text. Fixed text: "1 validation error detected: Value at '" + <member> + "' failed to satisfy constraint: Member must have value less than or equal to " + <model max>. Variable parts: the member name (endHourUtc, from the request's member) and the bound (23, from the Smithy @range on HourOfDayUtc). The literal 24 is the value submitted by this run and must not appear.

## Steps to Reproduce
1. Boot the emulator and point a backup-external client at its data listener.
2. Create an IAM role trusted by backup-external.amazonaws.com with the backup-external:AppliancePlatform permission, then CreateAppliance (EnvironmentType=EC2, NodeFaultTolerance=1, a valid NetworkConfiguration, a <=64-char ClientToken) and take ApplianceArn from the response.
3. PUT /appliances/appliance/{ApplianceArn}/agent-upgrade-settings with EnableAutoUpgrade=true, StartHourUtc=2, EndHourUtc=24 (i.e. call PutAgentUpgradeSettings with EndHourUtc one past the modeled @range max of 23).
4. Inspect the 400 body: $.message is "1 validation error detected: Value '24' at 'endHourUtc' failed to satisfy constraint: Member must have value less than or equal to 23" instead of AWS's "1 validation error detected: Value at 'endHourUtc' failed to satisfy constraint: Member must have value less than or equal to 23".
5. Re-replay behavioral check backup-external.put-agent-upgrade-settings-end-hour-24-rejected to confirm the fix (it then goes on to assert the refused call left the stored window unchanged and that a 2-23 window stores and reads back as (true, 2, 23)).
