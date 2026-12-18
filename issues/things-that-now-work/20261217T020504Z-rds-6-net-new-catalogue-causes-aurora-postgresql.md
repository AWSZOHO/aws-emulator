Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds.aurora-postgresql-unknown-version-16-99-rejected-leaving-no-cluster rds.postgres-18-4-orderable-on-t4g-micro-and-created-instance-echoes-the-release rds.postgres-18-4-create-with-postgres17-parameter-group-rejected rds.oracle-vn8mswin1258-character-set-accepted-and-reported rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted rds.oracle-unlisted-character-set-rejected-us7ascii-accepted rds.oracle-unlisted-national-character-set-rejected-utf8-accepted rds.cluster-parameters-marker-pages-cover-group-once rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds.aurora-postgresql-unknown-version-16-99-rejected-leaving-no-cluster|run#5|AssertionError|assert [v["EngineVersion"] for v in listed] == [NEIGHBOUR], (
Issue-Key: rds.postgres-18-4-orderable-on-t4g-micro-and-created-instance-echoes-the-release|run#5|AssertionError|assert shape == [("postgres", _RELEASE, _FAMILY)], (
Issue-Key: rds.postgres-18-4-create-with-postgres17-parameter-group-rejected|run#17|AssertionError|assert (message.startswith("The parameter group ") and older in message
Issue-Key: rds.oracle-vn8mswin1258-character-set-accepted-and-reported|run#8|AssertionError|assert _CHARSET in listed, f"{_ENGINE} {version} must offer {_CHARSET}; offers {sorted(listed)!r}"
Issue-Key: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1|run#19|AssertionError|assert inst.get("CharacterSetName") == _CHARSET, (
Issue-Key: rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted|run#19|AssertionError|assert inst.get("CharacterSetName") == _CHARSET, (
Issue-Key: rds.oracle-unlisted-character-set-rejected-us7ascii-accepted|_refusal#18|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Key: rds.oracle-unlisted-national-character-set-rejected-utf8-accepted|_refusal#18|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {answer!r}")
Issue-Key: rds.cluster-parameters-marker-pages-cover-group-once|run#6|AssertionError|assert len(pages) >= 2, f"a fresh group answered {len(pages)} page(s) of {_PAGE}; expected more"
Issue-Key: rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected|run#8|AssertionError|assert len(tunable) >= 21, (
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# rds: 6 net-new catalogue causes — aurora-postgresql 16.8 and postgres 18.4 absent from the engine-version catalogue, the Oracle character-set catalogue holds two entries, CharacterSetName is never published, unlisted Oracle character sets are accepted, and default cluster parameter groups are nearly empty

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBEngineVersions

## Description
Six net-new root causes, all in the read-only reference catalogues RDS serves and in the validation that depends on them. (Related open issues 20261214T003459Z-rds-reserved-db-instance-offering-and-parameter-catalogs, 20261212T191206Z-rds-read-only-catalog-surfaces-serve-emulator-authored and 20261216T232132Z-rds-read-only-reference-catalogs-serve-emulator-authored describe the same family from other checks; none of them owns the replay keys listed here.)

Cause 1 of 6: aurora-postgresql 16.8 is absent from DescribeDBEngineVersions.
AWS: recorded behavior only — DescribeDBEngineVersions(Engine='aurora-postgresql', EngineVersion='16.8') returns exactly one row whose EngineVersion is '16.8'. The check needs that neighbour version to exist in order to contrast it with the unknown 16.99.
Emulator: the listing is empty.
Why: a client that pins a supported Aurora PostgreSQL minor cannot discover it, and cannot distinguish 'this version does not exist' from 'the catalogue does not carry it'.
Fix: the engine-version catalogue behind DescribeDBEngineVersions.
Traces: rds.aurora-postgresql-unknown-version-16-99-rejected-leaving-no-cluster.

Cause 2 of 6: postgres 18.4 is absent from the engine-version and orderable-option catalogues, and the resulting create refusal words a catalogue miss instead of the parameter-group-family mismatch.
AWS: recorded behavior only — DescribeDBEngineVersions(Engine='postgres', EngineVersion='18.4') returns exactly one row, in DBParameterGroupFamily 'postgres18', and it is orderable on db.t4g.micro. CreateDBInstance for postgres 18.4 with a postgres17-family DB parameter group is then refused with a message that begins 'The parameter group ' and names both the group and the two families.
Emulator: the listing is empty, so 18.4 is unorderable, and the create is refused with 'Cannot find version 18.4 for postgres' — a catalogue-miss sentence that names neither the group nor either family.
Why: a client cannot create, or even discover, a current PostgreSQL major, and the refusal it does get points at the wrong thing (an unknown version rather than a parameter-group family mismatch), so it cannot fix its request.
Fix: the engine-version and orderable-option catalogues, and the CreateDBInstance parameter-group-family validation that must run once the version resolves.
Traces: rds.postgres-18-4-orderable-on-t4g-micro-and-created-instance-echoes-the-release, rds.postgres-18-4-create-with-postgres17-parameter-group-rejected.

Cause 3 of 6: the Oracle SupportedCharacterSets catalogue holds only two entries.
AWS: recorded behavior only (documented at UserGuide/Appendix.OracleCharacterSets.html) — DescribeDBEngineVersions for oracle-se2 publishes the full RDS for Oracle character-set list in SupportedCharacterSets, including VN8MSWIN1258.
Emulator: it publishes ['AL32UTF8', 'WE8ISO8859P15'] only.
Why: every client that picks a database character set from the catalogue is restricted to two, and the catalogue cannot be used to decide which sets a create may legally name.
Fix: the SupportedCharacterSets/SupportedNcharCharacterSets rows in the engine-version catalogue.
Traces: rds.oracle-vn8mswin1258-character-set-accepted-and-reported.

Cause 4 of 6: DescribeDBInstances never reports CharacterSetName.
AWS: recorded behavior only — CharacterSetName is a CreateDBInstance input in the Smithy model and the created instance echoes it back on DBInstance.CharacterSetName; an Oracle instance created with CharacterSetName='JA16EUCTILDE' (or 'EL8MSWIN1253') reports that value once available.
Emulator: DescribeDBInstances reports CharacterSetName None for an instance created with one.
Why: the database character set is not observable at all, so a client cannot verify what it provisioned, and anything keyed on the instance's character set reads as unset.
Fix: the DBInstance state and its DescribeDBInstances/CreateDBInstance serializer — persist and publish CharacterSetName (and NcharCharacterSetName).
Traces: rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1, rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted.

Cause 5 of 6: CreateDBInstance accepts an Oracle character set RDS does not list.
AWS: recorded behavior only — a CharacterSetName outside the published list is refused with ('InvalidParameterValue', 'You tried to modify the character set to <value>, which isn\u2019t supported when creating an instance using version <major> of <engine>.'), and an NcharCharacterSetName outside the two national sets with the same sentence reading 'the NCHAR character set'. Fixed text around three variable parts: the rejected value from the request, the engine's major version and the engine name. The refused request creates no instance.
Emulator: both creates succeed, returning a DBInstance with DBInstanceStatus 'creating'.
Why: a client provisions an Oracle database on a character set the engine does not have; the mistake is never reported and the instance is left behind.
Fix: the CreateDBInstance validation for CharacterSetName / NcharCharacterSetName, keyed off the engine-version catalogue of Cause 3.
Traces: rds.oracle-unlisted-character-set-rejected-us7ascii-accepted, rds.oracle-unlisted-national-character-set-rejected-utf8-accepted.

Cause 6 of 6: a default DB cluster parameter group carries only a handful of parameters.
AWS: recorded behavior only — DescribeDBClusterParameters over a fresh aurora-mysql8.0 group returns hundreds of rows, so a MaxRecords=20 walk spans several marker pages, and the family offers at least 21 dynamic integer parameters that carry an AllowedValues range.
Emulator: a fresh group answers a single page of 20, and only 8 dynamic integer parameters with a range exist for aurora-mysql8.0.
Why: a client that enumerates tunable cluster parameters, or pages through them with a marker, sees a catalogue that is neither complete nor pageable; the ModifyDBClusterParameterGroup 20-parameter-per-request cap can therefore never be reached or tested.
Fix: the DB cluster parameter catalogue behind DescribeDBClusterParameters / DescribeEngineDefaultClusterParameters.
Traces: rds.cluster-parameters-marker-pages-cover-group-once, rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected.

## Evidence
rds.aurora-postgresql-unknown-version-16-99-rejected-leaving-no-cluster — AssertionError: aurora-postgresql 16.8 lists [].

rds.postgres-18-4-orderable-on-t4g-micro-and-created-instance-echoes-the-release — AssertionError: postgres 18.4 must be exactly one entry in family postgres18; got [].
rds.postgres-18-4-create-with-postgres17-parameter-group-rejected — AssertionError: the refusal must name the group and both families; got 'Cannot find version 18.4 for postgres'.

rds.oracle-vn8mswin1258-character-set-accepted-and-reported — AssertionError: oracle-se2 19.0.0.0.ru-2024-10.rur-2024-10.r1 must offer VN8MSWIN1258; offers ['AL32UTF8', 'WE8ISO8859P15'].

rds.oracle-ja16euctilde-database-stores-fullwidth-tilde-as-euc-a1c1 — AssertionError: DescribeDBInstances reports CharacterSetName None, expected 'JA16EUCTILDE'.
rds.oracle-unsupported-character-set-rejected-el8mswin1253-accepted — AssertionError: DescribeDBInstances reports CharacterSetName None, expected 'EL8MSWIN1253'.

rds.oracle-unlisted-character-set-rejected-us7ascii-accepted — AssertionError: the request was expected to be refused but succeeded: {'DBInstance': {'DBInstanceIdentifier': 'sim2real-ascii-afc4ddc2ca0a', 'Engine': 'oracle-se2', 'DBInstanceStatus': 'creating', ...}} for CharacterSetName='WE8DEC'; expected ('InvalidParameterValue', "You tried to modify the character set to WE8DEC, which isn't supported when creating an instance using version 19 of oracle-se2.").
rds.oracle-unlisted-national-character-set-rejected-utf8-accepted — same, for NcharCharacterSetName='AL32UTF8'; expected the 'NCHAR character set' wording.

rds.cluster-parameters-marker-pages-cover-group-once — AssertionError: a fresh group answered 1 page(s) of 20; expected more.
rds.modify-db-cluster-parameter-group-twenty-one-parameters-rejected — AssertionError: aurora-mysql8.0 offers only 8 dynamic integer parameters with a range.

Model: CreateDBInstance input carries CharacterSetName and NcharCharacterSetName as Strings and the output is DBInstance, which publishes them back.

## Steps to Reproduce
1. DescribeDBEngineVersions(Engine='aurora-postgresql', EngineVersion='16.8') — empty.
2. DescribeDBEngineVersions(Engine='postgres', EngineVersion='18.4') — empty; DescribeOrderableDBInstanceOptions for postgres 18.4 on db.t4g.micro — empty; CreateDBInstance(Engine='postgres', EngineVersion='18.4', DBParameterGroupName=<a postgres17-family group>) answers 'Cannot find version 18.4 for postgres'.
3. DescribeDBEngineVersions(Engine='oracle-se2', DefaultOnly=True) — SupportedCharacterSets holds only AL32UTF8 and WE8ISO8859P15.
4. CreateDBInstance(Engine='oracle-se2', CharacterSetName='JA16EUCTILDE', ...); once available, DescribeDBInstances reports CharacterSetName None.
5. CreateDBInstance(Engine='oracle-se2', CharacterSetName='WE8DEC', ...) and CreateDBInstance(Engine='oracle-se2', NcharCharacterSetName='AL32UTF8', ...) — both accepted.
6. CreateDBClusterParameterGroup(DBParameterGroupFamily='aurora-mysql8.0'), then page DescribeDBClusterParameters with MaxRecords=20 — one page; count dynamic integer parameters that carry a range — 8.
