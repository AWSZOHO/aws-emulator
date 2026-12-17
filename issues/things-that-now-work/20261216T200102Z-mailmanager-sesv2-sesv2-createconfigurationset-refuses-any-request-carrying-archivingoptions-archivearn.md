Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mailmanager__sesv2.create-configuration-set-with-an-archive-never-created-rejected mailmanager__sesv2.configuration-set-archiving-stores-each-sent-message-in-its-archive
Issue-Key: mailmanager__sesv2.create-configuration-set-with-an-archive-never-created-rejected|run#14|AssertionError|assert refused == expected, f"expected {expected!r}, got {refused!r}"
Issue-Key: mailmanager__sesv2|CreateConfigurationSet|NotImplemented
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 3722f48851f53b16a9bf8ace1a3de0c9bba9bb22

# sesv2 CreateConfigurationSet refuses any request carrying ArchivingOptions.ArchiveArn with 501 NotImplemented instead of creating (or validating) the set

> _Note: this issue was identified against the code base at commit `3722f48851f53b16a9bf8ace1a3de0c9bba9bb22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationSet

## Description
Cause 1 of 1: `CreateConfigurationSet` short-circuits with the scaffold's 501 `NotImplemented` whenever the request carries `ArchivingOptions.ArchiveArn`, so a configuration set can never be created with a MailManager archive attached, and the input validation AWS performs on that member never runs. Failing checks: mailmanager__sesv2.create-configuration-set-with-an-archive-never-created-rejected, mailmanager__sesv2.configuration-set-archiving-stores-each-sent-message-in-its-archive.

AWS: `ArchivingOptions` is a modeled, optional member of `CreateConfigurationSetRequest` (Smithy: CreateConfigurationSet.ArchivingOptions -> ArchivingOptions; ArchivingOptions.ArchiveArn @length min 20 max 1011, @pattern ^arn:(aws|aws-[a-z-]+):ses:[a-z]{2,4}-[a-z-]+-[0-9]:[0-9]{1,20}:mailmanager-archive/a-[a-z0-9]{24,62}$), and `GetConfigurationSet` returns `ArchivingOptions` in its output, so a set created with an archive must read back with `ArchivingOptions = {"ArchiveArn": <the ARN>}`. `CreateConfigurationSet` models `BadRequestException` (HTTP 400, "The input you provided is invalid"), and AWS uses it to refuse an `ArchiveArn` that resolves to no archive: HTTP 400, error code `BadRequestException`, message `Archive <ARN> does not exists` — the fixed text is `Archive <` ... `> does not exists`, and the only variable part is the `ArchiveArn` taken verbatim from the request. Recorded behavior also shows the sibling Region rule on the same member: HTTP 400, `BadRequestException`, message `Invalid Archive destination, must be in region <REGION>.` — fixed text `Invalid Archive destination, must be in region <` ... `>.`, the variable part being the Region the call executes in. The check is made BEFORE anything is created: after the refusal no configuration set of that name exists, and `GetConfigurationSet` for it answers HTTP 404 `NotFoundException` with message `Configuration set <NAME> does not exist.` (fixed text `Configuration set <` ... `> does not exist.`, variable part the requested set name).

Emulator: services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/create_configuration_set.rs returns `Err(crate::scaffolded::Scaffolded::not_implemented("CreateConfigurationSet with ArchivingOptions.ArchiveArn"))` as soon as `input.archiving_options` carries an `archive_arn`, before the name-collision, pool, tracking-domain and quota checks and before anything is stored. Replay observed HTTP 501 with error code `NotImplemented` and message `operation CreateConfigurationSet with ArchivingOptions.ArchiveArn is scaffolded but not implemented in this emulator` where AWS answered HTTP 400 `BadRequestException` / `Archive <...> does not exists` for a ghost ARN, and where AWS accepts a live same-Region ARN and creates the set.

Why: a client cannot create any configuration set that archives into Mail Manager — the happy path is unreachable, so no send through such a set can be archived and no downstream archive search can ever find a message. A client probing the negative case sees a 501 server-class failure (botocore surfaces `NotImplemented`, not a modeled `BadRequestException`), so retry/validation logic keyed on the modeled 400 input error misclassifies a plain bad request as an emulator/server outage. Because the stub fires before the create, callers also cannot distinguish "archive ARN rejected" from "operation unsupported".

Fix: the `CreateConfigurationSet` handler and its validation — remove the `not_implemented` short-circuit for `ArchivingOptions.ArchiveArn`, validate the ARN against the MailManager archive state (unknown archive -> `BadRequestException` 400 `Archive <arn> does not exists`; an ARN whose Region field is not the call's Region -> `BadRequestException` 400 `Invalid Archive destination, must be in region <region>.`) with nothing persisted on refusal, and on acceptance persist the archive ARN on the configuration-set record so `GetConfigurationSet` echoes `ArchivingOptions.ArchiveArn`. Note for the fixer: unblocking the create is necessary but not sufficient for mailmanager__sesv2.configuration-set-archiving-stores-each-sent-message-in-its-archive — once the set is created, sends through it must also deposit the message into the named archive so it becomes searchable, while sends through a set with no archiving options must not. This is NOT the same work item as 20261027T083802Z-sesv2-putconfigurationsetarchivingoptions-stub.md, which covers only the separate `PutConfigurationSetArchivingOptions` scaffold stub; this cause is in the already-implemented `create_configuration_set.rs` handler.

Traces: mailmanager__sesv2.create-configuration-set-with-an-archive-never-created-rejected (mismatch), mailmanager__sesv2.configuration-set-archiving-stores-each-sent-message-in-its-archive (error). Handler citation: services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/create_configuration_set.rs lines 189-201.

## Evidence
Check mailmanager__sesv2.create-configuration-set-with-an-archive-never-created-rejected:
  expected ('BadRequestException', 'Archive <arn:aws:ses:<region>:<account>:mailmanager-archive/a-<id>> does not exists', 400)
  got      ('NotImplemented', 'operation CreateConfigurationSet with ArchivingOptions.ArchiveArn is scaffolded but not implemented in this emulator', 501)
(the ARN in the expected message is the ghost ARN the request carried; it is template fill, not a required literal)

Check mailmanager__sesv2.configuration-set-archiving-stores-each-sent-message-in-its-archive:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateConfigurationSet operation: operation CreateConfigurationSet with ArchivingOptions.ArchiveArn is scaffolded but not implemented in this emulator
  (the check never reached its send/archive-search assertions)

Expected after the refusal, per the recordings: the set does not exist, GetConfigurationSet answers 404 NotFoundException 'Configuration set <name> does not exist.'; and the same create repeated with a live same-Region archive ARN succeeds, with GetConfigurationSet returning ArchivingOptions == {'ArchiveArn': <that ARN>}.

Emulator source: services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/create_configuration_set.rs:193-201 returns Scaffolded::not_implemented("CreateConfigurationSet with ArchivingOptions.ArchiveArn") whenever archiving_options.archive_arn is present.

## Steps to Reproduce
1. Boot the emulator (mailmanager + sesv2 both served).
2. mailmanager: CreateArchive(ArchiveName=<name>) -> ArchiveId a-<...>; GetArchive(ArchiveId) -> ArchiveArn arn:aws:ses:<region>:<account>:mailmanager-archive/<ArchiveId>.
3. sesv2: CreateConfigurationSet(ConfigurationSetName=<name>, ArchivingOptions={'ArchiveArn': <an ARN of the same form whose archive id was never minted>}).
   Observed: HTTP 501, code NotImplemented, 'operation CreateConfigurationSet with ArchivingOptions.ArchiveArn is scaffolded but not implemented in this emulator'.
   Expected: HTTP 400, code BadRequestException, 'Archive <that ARN> does not exists', and no configuration set created (GetConfigurationSet -> 404 NotFoundException 'Configuration set <name> does not exist.').
4. sesv2: CreateConfigurationSet(ConfigurationSetName=<name>, ArchivingOptions={'ArchiveArn': <the live ARN from step 2>}).
   Observed: same HTTP 501.
   Expected: HTTP 200, and GetConfigurationSet(ConfigurationSetName=<name>) returns ArchivingOptions == {'ArchiveArn': <the live ARN>}.
5. Send a message through that set and search the archive: the message must be retrievable from the archive; a message sent through a set without archiving options must not be.
