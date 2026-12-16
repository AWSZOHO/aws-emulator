Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.describe-fpga-image-attribute-reflects-load-permissions
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.describe-fpga-image-attribute-reflects-load-permissions|run#9|AssertionError|assert not resolved, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 669cfd2c660a6198cc4f8a9f34b79112bb63f207

# DescribeFpgaImageAttribute resolves public catalog AFIs the account does not own instead of refusing InvalidFpgaImageID.NotFound

> _Note: this issue was identified against the code base at commit `669cfd2c660a6198cc4f8a9f34b79112bb63f207`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFpgaImageAttribute

## Description
One net-new root cause in the ec2 service.

Cause 1 of 1: DescribeFpgaImageAttribute resolves an AFI id out of the whole FPGA-image store, including the seeded PUBLIC catalog rows owned by the `amazon` and `aws-marketplace` publisher accounts, so it describes an attribute of an AFI the calling account does not own. Failing check id: ec2.describe-fpga-image-attribute-reflects-load-permissions.

AWS: the Smithy model declares no error shapes for this operation (smithy_query operation=DescribeFpgaImageAttribute -> "errors": []; EC2 carries every documented code through the common ec2Query error channel), so the refusal itself is recorded behavior only. What the recording shows is that DescribeFpgaImageAttribute is OWNER-SCOPED: DescribeFpgaImages is documented to list three populations ("These include public AFIs, private AFIs that you own, and AFIs owned by other Amazon Web Services accounts for which you have load permissions"), but the attribute read resolves only AFIs of the caller, and every id outside that set — including each AFI returned by DescribeFpgaImages(Owners=["amazon"]) and DescribeFpgaImages(Owners=["aws-marketplace"]) — is refused with HTTP 400 and error code `InvalidFpgaImageID.NotFound`. The message is EC2's common missing-id sentence for the `fpga-image` resource type: its fixed text is EC2's wording for a resource id that names nothing, and its only variable part is the `FpgaImageId` taken verbatim from the request — exactly the sentence this crate already words in `crate::state::fpga_image_attribute_id_not_found` for an unknown id. No value from any one recording (no particular afi- id) is part of that requirement.

Emulator: for an account that owns no AFI at all (DescribeFpgaImages(Owners=["self"]) correctly answers an empty list), DescribeFpgaImageAttribute(FpgaImageId=<catalog afi>, Attribute="loadPermission") answers HTTP 200 with a populated `FpgaImageAttribute` for every catalogued AFI the replay probed — the check reports it "actually described {'afi-00000000000000089': 'SUCCESS', 'afi-0000000000000008b': 'SUCCESS', 'afi-0000000000000008d': 'SUCCESS'}" instead of refusing each one. The handler looks the id up with `store.fpga_images.get(&input.fpga_image_id)` and only answers `fpga_image_attribute_id_not_found` when the key is absent; the public catalog is seeded INTO that same map, so every published row resolves for every caller.

Why: a client cannot tell "an AFI I own" from "an AFI Amazon or a Marketplace vendor published". Code that probes an id to decide whether it may copy, reset or modify an AFI concludes it owns a catalog AFI and proceeds, where real AWS stops it with InvalidFpgaImageID.NotFound; and the loadPermission read discloses another account's AFI load-permission list, which AWS never returns to a non-owner. Negative-path tests that assert the refusal see a 200.

Fix: the resource resolution in the DescribeFpgaImageAttribute handler (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_fpga_image_attribute.rs) — the lookup must be narrowed to the AFIs of the calling account (the catalog rows seeded by crate::state::published_fpga_images carry the `amazon`/`aws-marketplace` owner aliases and publisher owner ids that identify them), with every other id answered through the existing `crate::state::fpga_image_attribute_id_not_found` refusal, in the same malformed-id -> DryRun -> not-found order the handler already keeps.

Traces: ec2.describe-fpga-image-attribute-reflects-load-permissions (behavioral check, verdict mismatch).

## Evidence
Failing check: [mismatch] ec2.describe-fpga-image-attribute-reflects-load-permissions

AssertionError raised at check_ec2_describe_fpga_image_attribute_reflects_load_permissions.py line 49:
  "expected every catalogued AFI to be unresolvable, but DescribeFpgaImageAttribute actually described {'afi-00000000000000089': 'SUCCESS', 'afi-0000000000000008b': 'SUCCESS', 'afi-0000000000000008d': 'SUCCESS'} -- a real source AFI now exists and this check should be rewritten to copy it and compare load permissions"

Expected (recorded AWS): for a caller that owns no AFI, DescribeFpgaImageAttribute on every AFI listed by DescribeFpgaImages(Owners=["amazon"]) / (Owners=["aws-marketplace"]) answers HTTP 400, Error.Code = InvalidFpgaImageID.NotFound, with EC2's common missing-id sentence naming the requested FpgaImageId.

Actual (emulator): HTTP 200 with a populated FpgaImageAttribute (loadPermission) for each of those catalog AFIs.

Positive controls inside the same check passed, so the read side is neither broken nor denied: DescribeFpgaImages(Owners=["self"]) returned [] and the amazon/aws-marketplace catalog was non-empty.

Code path: services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_fpga_image_attribute.rs:175 resolves `store.fpga_images.get(&input.fpga_image_id)` with no owner predicate; services/service-com-amazonaws-ec2-amazonec2/src/state/published_fpga_images.rs seeds the public catalog into that same `fpga_images` map (FPGA_IMAGE_OWNER_ALIAS_AMAZON / FPGA_IMAGE_OWNER_ALIAS_AWS_MARKETPLACE, AMAZON_FPGA_IMAGE_OWNER_ID / AWS_MARKETPLACE_FPGA_IMAGE_OWNER_ID).

## Steps to Reproduce
1. Boot the emulator and use an account that has created no Amazon FPGA Image.
2. ec2 describe-fpga-images --owners self  -> confirm the FpgaImages list is empty.
3. ec2 describe-fpga-images --owners amazon  (and --owners aws-marketplace) -> note any returned FpgaImageId.
4. ec2 describe-fpga-image-attribute --fpga-image-id <that id> --attribute loadPermission
   Expected: HTTP 400, Error.Code InvalidFpgaImageID.NotFound, EC2's missing-id sentence naming that fpga-image id.
   Actual: HTTP 200 carrying FpgaImageAttribute with the AFI's load permissions.
5. Re-replay behavioral check ec2.describe-fpga-image-attribute-reflects-load-permissions to confirm.
