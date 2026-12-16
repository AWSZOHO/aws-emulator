Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: fis.experiment-template-ids-are-random-ext-ids
Issue-Shape-Id: com.amazonaws.fis#FaultInjectionSimulator
Issue-Key: fis.experiment-template-ids-are-random-ext-ids|_new_template#5|AssertionError|assert re.search(r"[A-Za-z]", tid[3:]), (
Issue-Finder-Service: com.amazonaws.fis#FaultInjectionSimulator
Issue-Trace-Services: com.amazonaws.fis#FaultInjectionSimulator
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# CreateExperimentTemplate mints sequential zero-padded counter ids (EXT000000000001) instead of random EXT ids

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperimentTemplate

## Description
Cause 1 of 1: the experiment-template id minted by CreateExperimentTemplate is a zero-padded decimal counter rather than the random identifier FIS issues, so consecutive creates return ids that differ by one and contain no letter. Failing check: fis.experiment-template-ids-are-random-ext-ids.

AWS: recorded behavior only — the Smithy model does not pin the id's format (ExperimentTemplate.id -> ExperimentTemplateId, string, @length(min 0, max 64), pattern ^[\S]+$, so the model permits anything non-whitespace). The recording shows FIS minting the id as the literal prefix 'EXT' followed by 12-14 characters of [A-Za-z0-9] that are drawn at random: at least one of them is a LETTER, two ids minted back to back share no long leading run, and the suffixes read as base-62 numerals are far apart and do not advance by a fixed step. The ARN is arn:aws:<partition>:fis:<region>:<account>:experiment-template/<that id>, i.e. the id is opaque and unguessable; nothing in AWS's response lets a caller derive the next template's id from the previous one.

Emulator: the first create in a fresh store answers id 'EXT000000000001', the next 'EXT000000000002', and so on — 'EXT' followed by a fixed-width suffix that holds a monotonic sequence number, all digits, no letter, each id exactly +1 from the previous one. The check fails at the first create with: AssertionError: template n0 id 'EXT000000000001' has only digits after EXT. (The distinctness, shared-prefix and base-62-step assertions in the same check are violated by the same counter.) The only thing the emulator gets right is the EXT prefix and the overall length; the content is a counter, not a random value. The same minting helper serves experiment ids ('EXP' + counter), so the defect is in the shared id minter, not in one operation.

Why: a client that stores, logs or compares these ids gets ids that are predictable across accounts and runs — template N's id reveals that N-1 templates exist and what the next create will return. Tests and fixtures recorded against real FIS (and any client that round-trips an id through a regex or derives the resource segment of an ARN) see a value shaped unlike anything AWS issues, and two independently seeded emulator instances hand out the SAME ids for different templates, so an id is no longer a stable key for a template. Anything keyed on id uniqueness across stores (cross-account references, de-duplication, cached lookups) silently collides.

Fix: the id minter in the FIS service's state, which CreateExperimentTemplate calls for every new record — it must produce a random alphanumeric suffix containing at least one letter rather than a formatted sequence number, while keeping the resource prefixes and whatever internal ordering the paginators need (the page tokens currently lean on the lexicographic-equals-minting order of the counter, so pagination must be re-based on insertion order rather than on id ordering, and the id-shape recogniser used for next-token and ARN parsing must accept lower-case letters too). The experiment-id path shares the same helper and must change with it.

Traces: fis.experiment-template-ids-are-random-ext-ids. Relevant code: services/service-com-amazonaws-fis-faultinjectionsimulator/src/ops/create_experiment_template.rs:268 (store.mint_template_id()); services/service-com-amazonaws-fis-faultinjectionsimulator/src/state.rs:2566 (template_seq counter), :2573 (mint_template_id), :2579 (mint_experiment_id), :2892 (format_id — zero-padded base-36 of the sequence number), :2920 (is_minted_id — requires exactly ID_SUFFIX_LEN digits/upper-case).

## Evidence
Expected (real AWS FIS, per the recorded check): CreateExperimentTemplate returns experimentTemplate.id matching EXT[A-Za-z0-9]{12,14} with at least one letter after 'EXT'; four consecutive creates return four distinct ids that share at most 6 leading characters after 'EXT', are at least 62^6 apart as base-62 numerals, and whose consecutive differences are not all equal; arn is arn:aws[a-z-]*:fis:<region>:<account>:experiment-template/<id>.

Actual (emulator): the first create returns id 'EXT000000000001' — only digits after 'EXT' — and subsequent creates return 'EXT000000000002', 'EXT000000000003', ... i.e. a +1 counter.

Failure as reported by the suite:
  [mismatch] fis.experiment-template-ids-are-random-ext-ids
  File "check_fis_experiment_template_ids_are_random_ext_ids.py", line 83, in _new_template
    assert re.search(r"[A-Za-z]", tid[3:]), (
  AssertionError: template n0 id 'EXT000000000001' has only digits after EXT

Note on values: 'EXT000000000001' is this run's first id, not a requirement — the requirement is the SHAPE (fixed text 'EXT' + 12-14 random [A-Za-z0-9] containing a letter) and the absence of any counting relationship between successive ids.

## Steps to Reproduce
1. Create an IAM role trusted by fis.amazonaws.com (no permissions needed; the template's only action is aws:fis:wait).
2. Call fis.CreateExperimentTemplate four times against a fresh emulator, each with a unique clientToken, description='wait-only template n<i>', the role's ARN, stopConditions=[{source: 'none'}], targets={}, actions={pause: {actionId: 'aws:fis:wait', parameters: {duration: 'PT1M'}}}.
3. Read experimentTemplate.id from each response.
4. Observe 'EXT000000000001'..'EXT000000000004': no letter after the 'EXT' prefix, a shared 11-character leading run, and a constant step of 1 between consecutive ids. Real FIS returns four unrelated random EXT ids, each containing at least one letter.
