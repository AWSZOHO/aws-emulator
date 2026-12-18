Issue-Source: trace-sweep-divergence
Issue-Trace: evs-catalog-get-versions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: evs-catalog-get-versions
Issue-Shape-Id: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Key: evs|GetVersions|2xx->2xx|$.instanceTypeEsxVersions[instanceType="i4i.metal"].esxVersions[*]
Issue-Key: evs|GetVersions|2xx->2xx|$.instanceTypeEsxVersions[instanceType="i7i.metal-24xl"].esxVersions[*]
Issue-Key: evs|GetVersions|2xx->2xx|$.instanceTypeEsxVersions[instanceType="i7i.metal-48xl"].esxVersions[*]
Issue-Key: evs|GetVersions|2xx->2xx|$.instanceTypeEsxVersions[instanceType="i7ie.metal-24xl"]
Issue-Key: evs|GetVersions|2xx->2xx|$.instanceTypeEsxVersions[instanceType="r7i.metal-24xl"]
Issue-Key: evs|GetVersions|2xx->2xx|$.instanceTypeEsxVersions[instanceType="r7i.metal-48xl"]
Issue-Key: evs|GetVersions|2xx->2xx|$.vcfVersions[*]
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Trace-Services: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# GetVersions serves a stale, over-broad EVS version catalogue

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVersions

## Description
GetVersions answers 200 with a body whose service catalogue diverges from the recorded AWS catalogue in three independent ways. All three come from the one hard-coded catalogue in the service's state module (`crate::state::OFFERED_ESX_BUILDS`, `crate::state::PROVIDED_INSTANCE_TYPES`, `crate::state::PROVIDED_VCF_VERSIONS`), which `GetVersions` projects verbatim and which the create paths also judge requests against, so the same data is wrong in the discovery call and in validation.

Cause 1 of 3 — the offered ESX build list is missing the ESXi 9.1.1 build, so every instance type's esxVersions is short by one and shifted.
AWS: Smithy: GetVersions output member `instanceTypeEsxVersions` (InstanceTypeEsxVersionsList) is @required; `InstanceTypeEsxVersionsInfo$esxVersions` is "The list of ESX versions offered for this instance type" (EsxVersion, @length max 128). The model does not fix the catalogue contents, so this is recorded behavior: the recording's esxVersions for i4i.metal / i7i.metal-24xl / i7i.metal-48xl carries TEN builds, with `ESXi-9.1.1.0.25714478` at index 6 — i.e. the ESXi 9 release-line builds are listed before the later 8.0U3 builds, and `ESXi-8.0U3i-25205845`, `ESXi-8.0U3j-25429389`, `ESXi-8.0U3k-25595708` follow at indices 7, 8 and 9.
Emulator: the list is NINE builds long and has no 9.1.1 build at all, so from index 6 onward every element is one position early (`esxVersions[6]` is `ESXi-8.0U3i-25205845` where AWS reports `ESXi-9.1.1.0.25714478`, [7] is `ESXi-8.0U3j-25429389` where AWS reports `ESXi-8.0U3i-25205845`, [8] is `ESXi-8.0U3k-25595708` where AWS reports `ESXi-8.0U3j-25429389`) and `esxVersions[9]` is absent where AWS reports `ESXi-8.0U3k-25595708`. The same shift repeats for all three instance types the emulator does report.
Why: a client that reads the newest offered build out of the catalogue (or indexes a known position in it) never sees the 9.1.1 build, so it cannot request it and, since the service also resolves a host's ESX version out of this list, a host asked for that build is rejected as unavailable even though AWS offers it.
Fix: the catalogue data in the service's state module — the offered-build list that `instance_type_esx_versions()` projects — not the GetVersions handler, which already reads whatever the catalogue holds.
Traces: evs-catalog-get-versions#task#1.

Cause 2 of 3 — half the provided EC2 instance types are missing, and the builds are reported as offered on every type.
AWS: Smithy: `InstanceType` enum declares six values — i4i.metal, i7i.metal-24xl, i7i.metal-48xl, r7i.metal-24xl, r7i.metal-48xl, i7ie.metal-24xl — and `InstanceTypeEsxVersionsInfo$instanceType` is @required. Recorded behavior: AWS returns one instanceTypeEsxVersions entry per provided type, including `r7i.metal-24xl`, `r7i.metal-48xl` and `i7ie.metal-24xl`, and the per-type build lists are NOT identical: the recorded `r7i.metal-24xl` entry offers exactly the five ESXi 9 release-line builds (`ESXi-9.0.2.0.25148076`, `ESXi-9.0.2.0100.25595025`, `ESXi-9.1.0.0100.25433460`, `ESXi-9.1.0.0200.25557999`, `ESXi-9.1.1.0.25714478`) and none of the 8.0U3 builds.
Emulator: instanceTypeEsxVersions carries only three entries (i4i.metal, i7i.metal-24xl, i7i.metal-48xl); the entries for r7i.metal-24xl, r7i.metal-48xl and i7ie.metal-24xl are missing entirely. Each entry it does report copies the whole offered-build list, so it states that every build is offered on every instance type, where the recording shows newer hardware offering only the ESXi 9 line.
Why: a client discovering what hardware it may pass to CreateEnvironment/CreateEnvironmentHost is told three of the six provided types do not exist, so it never offers them to its user and a request naming one is rejected; and for the types that are reported it is told an 8.0U3 build is installable on hardware AWS offers only ESXi 9 builds for, so a build the client picks from the catalogue can be refused at create time.
Fix: the catalogue data and its projection in the service's state module — the provided-instance-type list and the per-type build list `instance_type_esx_versions()` builds (it must key builds by instance type rather than emit the full list for each).
Traces: evs-catalog-get-versions#task#1.

Cause 3 of 3 — the third vcfVersions entry diverges as a whole element.
AWS: Smithy: `vcfVersions` (VcfVersionList) is @required; `VcfVersionInfo` requires vcfVersion, status, defaultEsxVersion and instanceTypes, where defaultEsxVersion is "The default ESX version for this VCF version. It is based on Broadcom's Bill Of Materials (BOM)" and instanceTypes is "EC2 instance types provided by Amazon EVS for this VCF version for creating environments". Recorded behavior: the replay reports `$.vcfVersions[2]` as a diverging key (the element-level report; the replay detail string is truncated before printing its expected value, so the exact recorded member values for this entry must be read back off the fixture).
Emulator: `provided_vcf_versions()` builds the third entry from the same catalogue as the two causes above — it reports vcfVersion SELF_DEPLOYED, status AVAILABLE, defaultEsxVersion `ESXi-9.0.2.0.25148076` and instanceTypes = the three-type provided list — and the recording does not match it.
Hypothesis: the mismatch is the same stale data, i.e. the entry's defaultEsxVersion is not the build AWS's current Bill Of Materials names for that version and/or its instanceTypes omits the three missing types; fixing causes 1 and 2 in the shared catalogue is expected to fix this entry too, but the fixer must confirm the entry member-by-member against the fixture rather than assume it.
Why: a client reads defaultEsxVersion and instanceTypes out of this entry to decide what to pass to CreateEnvironment, so a wrong default build or a short instance-type list makes it build a request AWS would have accepted differently.
Fix: the same catalogue data in the service's state module, as projected into VcfVersionInfo by `provided_vcf_versions()`.
Traces: evs-catalog-get-versions#task#1.

None of the six open evs issues covers this operation: they concern CreateEnvironment secrets/connectors, UpdateEnvironmentConnector's deletion gate, GetEnvironment's kmsKeyId default, the DeleteEnvironment cascade, DeleteEnvironmentHost's predicate and CreateEnvironmentHost placement groups. This is net-new.

## Evidence
Fixture evs-catalog-get-versions, step task#1, GetVersions. Expected status 200, actual status 200 — the body diverges, not the status, and no error code is involved.

Replay detail (verbatim, truncated by the replay reporter at the last line):
  $.instanceTypeEsxVersions[instanceType="i4i.metal"].esxVersions[6]: value_mismatch (expected 'ESXi-9.1.1.0.25714478', got 'ESXi-8.0U3i-25205845')
  $.instanceTypeEsxVersions[instanceType="i4i.metal"].esxVersions[7]: value_mismatch (expected 'ESXi-8.0U3i-25205845', got 'ESXi-8.0U3j-25429389')
  $.instanceTypeEsxVersions[instanceType="i4i.metal"].esxVersions[8]: value_mismatch (expected 'ESXi-8.0U3j-25429389', got 'ESXi-8.0U3k-25595708')
  $.instanceTypeEsxVersions[instanceType="i4i.metal"].esxVersions[9]: missing (expected 'ESXi-8.0U3k-25595708', got None)
  ... the identical four-line shift repeats for instanceType="i7i.metal-24xl" and instanceType="i7i.metal-48xl" ...
  $.instanceTypeEsxVersions[instanceType="r7i.metal-24xl"]: missing (expected {'esxVersions': ['ESXi-9.0.2.0.25148076', 'ESXi-9.0.2.0100.25595025', 'ESXi-9.1.0.0100.25433460', 'ESXi-9.1.0.0200.25557999', 'ESXi-9.1.1.0.25714478'], 'instanceType': 'r7i.metal-24xl'}, got None)

Diverging keys, from the cluster's divergence_key: $.instanceTypeEsxVersions[instanceType="i4i.metal"].esxVersions[6..9], $.instanceTypeEsxVersions[instanceType="i7i.metal-24xl"].esxVersions[6..9], $.instanceTypeEsxVersions[instanceType="i7i.metal-48xl"].esxVersions[6..9], $.instanceTypeEsxVersions[instanceType="i7ie.metal-24xl"], $.instanceTypeEsxVersions[instanceType="r7i.metal-24xl"], $.instanceTypeEsxVersions[instanceType="r7i.metal-48xl"], $.vcfVersions[2].

Expected (AWS, recorded): ten offered ESX builds per reported instance type with ESXi-9.1.1.0.25714478 at index 6; six instanceTypeEsxVersions entries, one per modelled InstanceType, with per-type build lists that differ (r7i.metal-24xl carries only the five ESXi 9-line builds).
Actual (emulator): nine builds, no 9.1.1 build, identical list on every entry; only three entries (i4i.metal, i7i.metal-24xl, i7i.metal-48xl); third vcfVersions entry diverges.

Source of the behavior in the checkout: services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs lines 3244-3281 (OFFERED_ESX_BUILDS, nine builds, no 9.1.1 entry), line 3333 (PROVIDED_INSTANCE_TYPES = ["i4i.metal", "i7i.metal-24xl", "i7i.metal-48xl"]), lines 3345-3367 (PROVIDED_VCF_VERSIONS), lines 3494+ (provided_vcf_versions) and 3534-3543 (instance_type_esx_versions, which maps the full OFFERED_ESX_BUILDS onto every provided instance type). The handler at src/ops/get_versions.rs lines 169-172 only projects these.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture evs-catalog-get-versions, step task#1 (POST GetVersions with an empty request body).
2. Compare the 200 response body against the recorded one:
   - count instanceTypeEsxVersions entries: the emulator returns 3, the recording 6 (r7i.metal-24xl, r7i.metal-48xl and i7ie.metal-24xl are absent).
   - read instanceTypeEsxVersions[instanceType="i4i.metal"].esxVersions: the emulator returns 9 entries with no ESXi-9.1.1.0.25714478; the recording returns 10 with that build at index 6.
   - read the recorded r7i.metal-24xl entry: its esxVersions holds only the five ESXi 9-line builds, not every offered build.
   - compare vcfVersions[2] member by member against the recording.
3. Re-run the replay after the catalogue fix; the step must report passed with zero diverging keys.
