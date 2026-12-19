Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-catalog-get-inventory-schema
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-catalog-get-inventory-schema ssm-catalog-describe-available-patches ssm-create-patch-baseline-and-inspect-patches ssm-describe-effective-patches-for-new-baseline ssm-patch-baseline-create-describe-effective-delete ssm-catalog-list-documents ssm-catalog-list-document-versions ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetInventorySchema|2xx->2xx|$.Schemas[*]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="074a4102-a899-bfeb-951e-54886ef086d3"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="078247e9-18ec-2845-5047-13a388e7802d"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="0ac947b1-348b-69ba-6afc-0e0e1e544761"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="0c77935c-be89-8615-d45b-5a54b75a1785"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="0c8f927c-ddf2-1941-23af-ea12d8ad1c69"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="0dcdbedf-aef2-c3b4-3480-43fc7bb9458f"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="0fe774ae-3b56-dba6-08e7-7c267767f361"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="111134e3-da6c-e996-3956-774b97883de4"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="12413146-c390-acb0-0e9d-a8b2b8381241"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="14b50e32-43cd-7a8e-8c62-49edc48ad59d"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="161be78f-862b-3d14-cc03-5e74403bedc5"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="19011d35-6769-01e8-aa14-748cf15ecc99"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="1d354895-5ca8-5215-1e82-cc6b356c0d84"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="214b4fb6-3503-0a96-ad4d-2db850d7ba7a"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="294dcc19-bb70-d870-df63-b666d5c48701"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="2b7c9402-2a0d-b1ed-4aa6-949908cc6d35"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="30fc7cf2-1daf-61e2-73b5-f724cc910fdd"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="31905d2e-6053-6da5-29da-f4c13d281434"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="361c73d5-66bd-42ae-3456-be07ef791588"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="37f21614-16e7-c0a9-f4ab-e5e301887d6b"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="3b5d66c0-f92a-41e7-cd09-158ec03e763f"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="3f4272b7-a677-26b1-030e-fbe699988630"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="41d69aa9-7fb6-3a04-d680-3efcf2f15253"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="44f46401-45ba-13b3-165f-ca7a4a5e9446"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="46ae47c4-a563-84fd-59da-48a6118dd02f"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="4fa1df05-66f9-c64f-f482-879e85ad99ae"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="4fb48f0b-2c5f-84f3-17e3-4c73d92c9b69"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="551a0a7a-47ae-d333-51f7-520ae8f26129"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="56ef8665-fea1-e8e8-badc-a11ef185ffdf"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="58c3c6df-6693-f97e-1fac-b32f5234d8f3"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="5a4d0fc4-c7e3-96eb-59e9-7d3ecbbde70b"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="5fcde12a-8dcc-26ce-fb9b-722077b14e57"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="6685394d-36fe-e9ce-aed7-395a2e0efe13"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="691045e8-24f8-1632-28e4-f4be6f7af5d3"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="69675a86-4edc-4545-6076-f5bbe3ccd1ac"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="70cc9ebc-5ba9-8842-3f09-e4db5f3c06b5"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="713b5e71-728d-ee4f-e103-03aa8b7cca48"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="7201dd66-ccf2-ccc7-7d79-2366af4255c4"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="7d06bcc0-07a5-4f23-ab11-7c72e70e220b"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="7e8fd528-1dcc-b779-a905-aebf2d9aeb71"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="81edae7b-725d-3ec6-7901-d97adb7139e8"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="87841da7-0f43-2c66-e7cf-6ac842eab950"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="8dd122c2-9210-e74d-65ce-52f253445fd3"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="901c2727-1e4f-ceb0-0ff0-7a1959037947"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="9089c52d-e78f-6188-49c2-6c3266172178"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="975ea660-c819-fb7c-ebe5-ab04d2adb79b"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="99a46da5-f6f0-3998-4483-05750b4f235e"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="9b66ce29-45d0-4dd1-3da2-3e460db1348a"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="9c8e5649-bd1c-a83c-d8f9-faf029191567"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="9ddf7604-00c0-b3fe-47a5-307bba02e585"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="9fa6cb64-394f-298b-f161-773608da9474"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="a00d9fa2-2c15-531b-99d8-f829a0ed37cb"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="a27a374a-f527-469b-8800-1a0397741178"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="a395cb2e-278a-4e59-ab7b-bb9bec9bcc45"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="a68b82b3-5763-7536-8d95-5bb7b7456566"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="a6c4d4d5-0e8a-bb24-adb8-7ef14ab1420c"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="a7700a15-e16e-27f9-05e0-316cb86759b4"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="aa960be2-0e9a-b6fa-4b3a-204bfa76e13c"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="abd0055e-474e-805d-f4ad-94f7c8e303e5"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="b119b55d-6905-0d76-155f-64697f6cbed0"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="b316494c-1090-59fc-cb02-4dc474877993"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="b65d6111-5f51-818e-59a6-b03596961c58"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="bbf9e649-f648-ce2f-fbe9-de0aa265f5f0"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="bf3789a1-906a-c5bc-d126-6b225716e551"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="c0beac9c-9ab3-6c25-5021-7ce82cc53c4f"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="c1e0b7f4-9ec9-7de1-11a8-cfb726dc7d4c"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="c79c058d-d455-bd03-10f0-b0598c076728"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="c7a6a00e-7f39-c808-ddea-8403f7ddf9ae"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="c9d476af-632d-6264-0ab3-a903be03d7d3"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="cb45b693-4687-7137-c611-6677d79808e3"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ccc54392-1fde-1f45-a6d3-4b27db678191"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ce9f84c1-8bfe-5654-f0c7-ebadd191a2c9"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="d06ce697-094e-e307-525c-9c5297032c86"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="d07c59cd-5ee5-c215-5493-b36caf2bbd17"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="d2d2d46b-db9b-afcb-0f40-b8225a684bff"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="d481204c-815a-ef0f-87bb-e7ab9934aa2d"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="d9189fbf-8385-ab50-fbde-3858b634969e"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="db8887d2-13ff-01f1-5823-a6b417969513"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="e03d5845-d884-49ab-1e63-444ac5a0aa92"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="e19ed301-40da-cd2f-ea44-08b9828a883c"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="e2c8fe39-4922-b0f7-c45f-4a129e627d2a"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="e2d74cdb-dd36-0053-a9f8-5e2b98d81c90"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="e355f61b-ee19-157d-b720-f6dad2096903"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="e3b2d7cb-39c8-376e-90cc-b6474707150f"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="e60e26b2-3c69-f18a-6d14-6f92996e2fbd"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ec4b6bc8-ea7a-6c03-de62-14257f9caa19"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ec58b124-73c0-de98-6128-5d43d7a334d7"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ecf3bf86-def2-f9d4-2b9a-9e59781871ee"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="edb272bf-8221-d821-9f06-cb04ace91e22"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ee35691e-f2e8-6d90-7feb-f5a98c5c7a19"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ef24d71d-8cc4-5413-9808-07751eaf8c02"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="f05a079b-2138-3c40-75e0-c04add2c3e1b"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="f35e3184-f9da-9561-955a-7f88a6f5da89"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="f51ded3d-c2b4-5dce-0b45-982a79fca6c7"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="f61088b6-1a40-0c2f-1d24-3d74271f8359"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="f67257fc-2874-e32f-be07-07512f86082a"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="fb67c420-7de1-6f46-fee8-2f1a25437ac3"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="fc17c7ec-589b-ae21-9ec1-2f80876a2afa"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="fee570ca-5280-c0ac-2a9b-2d9ddc415175"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ff17d4d0-5c9e-5a94-6882-85badcc19e14"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="00bbd207-2777-b2d7-b324-86879616b2b6"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="3e6c47a1-4c26-7461-c762-8f571f4df54c"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="5531f884-1390-1568-d330-936d1bbd7e74"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="7e52baa1-14f6-f592-4c27-949abd2bb775"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="84e10862-9b64-f035-f80f-6760d7d1b6f5"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="903b70f7-a7de-3833-93a4-c01df23553bd"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="98a6b16c-651a-c2d8-ccf8-8f01340f921b"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="a6e80f1e-21eb-fd6d-35b8-7d95f78a975e"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="b0566815-a0b8-cb4d-c955-a508dd9e06fa"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="ce232fe4-5402-2732-1b34-81aca2ff9276"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="cfcd4b06-22d1-078b-c5c3-fb94ec38ace4"]
Issue-Key: ssm|DescribeAvailablePatches|2xx->2xx|$.Patches[Id="f8124d43-6ac6-1ad1-e8ae-2d6e4fa584ae"]
Issue-Key: ssm|DescribeEffectivePatchesForPatchBaseline|2xx->2xx|$.EffectivePatches[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureCloudWatch"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ConfigureCloudWatch"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateImage"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateSnapshot"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-CreateSnapshot"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-DeleteSnapshot"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-DeleteSnapshot"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-FindWindowsUpdates"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallApplication"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallApplication"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallPowerShellModule"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallPowerShellModule"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallWindowsUpdates"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-JoinDirectoryServiceDomain"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-JoinDirectoryServiceDomain"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-PatchInstanceWithRollback"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-PatchInstanceWithRollback"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RefreshAssociation"].SchemaVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-ResizeInstance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunDocument"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunInspecChecks"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunPatchBaseline"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-RunRemoteScript"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartEC2Instance"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartInteractiveCommand"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartNonInteractiveCommand"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StartPortForwardingSessionToRemoteHost"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-StopEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-TerminateEC2Instance"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-TerminateEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-UpdateLinuxAmi"].Categories
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-UpdateLinuxAmi"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-ApplyAnsiblePlaybooks"].CreatedDate
Issue-Key: ssm|GetParameter|2xx->2xx|$.Parameter.DataType
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d0db5af99de2d11fba2310abe28cfc001ee0ed7b

# SSM reference catalogs are synthesized, so patch, inventory-schema, document and public-parameter reads diverge

> _Note: this issue was identified against the code base at commit `d0db5af99de2d11fba2310abe28cfc001ee0ed7b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInventorySchema

## Description
SSM serves several AWS-owned reference catalogs that a caller does not create: the default inventory item schemas, the Windows/Linux patch catalog, the effective-patch view of a patch baseline, the Amazon-owned SSM document catalog, and the /aws/service public parameters. In this emulator each of those is populated from locally synthesized data rather than reproducing the catalog AWS serves, so every read of them answers 200 with contents that do not match AWS. NINE separate causes are bundled here; all are status 200 -> 200 body divergences.

There is an older open issue, 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md, covering part of this ground (its Issue-Trace-Ids name ssm-catalog-describe-available-patches, ssm-create-patch-baseline-and-inspect-patches, ssm-describe-effective-patches-for-new-baseline and ssm-catalog-list-documents). The replay does NOT report these clusters as owned by it (owned_by is empty for every cause below), so they are filed here; causes 3, 6, 8 and 9 are outside that issue's trace list entirely. Treat that issue as related, not as coverage.

--- Cause 1 of 9: GetInventorySchema returns a different set of default inventory item types ---
AWS: GetInventorySchema with no TypeName returns the full list of default (AWS:*) inventory item schemas, each an InventoryItemSchema {TypeName (pattern ^(AWS|Custom):.*$), Version, Attributes}. Smithy: com.amazonaws.ssm#InventoryItemSchema, members TypeName/Version/Attributes required. Recorded behavior: the response includes AWS:PatchSummary at index 8 with its 24 attributes (PatchGroup, BaselineId, SnapshotId, OwnerInformation, InstalledCount, InstalledPendingRebootCount, InstalledOtherCount, InstalledRejectedCount, NotApplicableCount, UnreportedNotApplicableCount, MissingCount, FailedCount, AvailableSecurityUpdateCount, OperationType, OperationStartTime, OperationEndTime, InstallOverrideList, RebootOption, LastNoRebootInstallOperationTime, ExecutionId, NonCompliantSeverity, SecurityNonCompliantCount, CriticalNonCompliantCount, OtherNonCompliantCount) at Version 1.0, plus the entries AWS returns at indexes 3, 9, 13 and 14.
Emulator: serves a shorter/differently ordered catalog. At index 8 it serves AWS:PatchCompliance (attributes Title, KBId, Classification, Severity, State, InstalledTime) where AWS serves AWS:PatchSummary, and indexes 3, 9, 13 and 14 likewise carry a different TypeName/Attributes pair. AWS:PatchSummary is absent from the served set.
Why: a client that enumerates inventory schemas to build an inventory query (or that validates a PutInventory payload against the schema for its type) finds no AWS:PatchSummary type, so patch-summary inventory cannot be queried or written at all, and any attribute-name lookup against the other shifted types resolves to the wrong attribute list.
Fix: the seeded default inventory-schema table behind the GetInventorySchema handler in the ssm service crate.
Traces: ssm-catalog-get-inventory-schema#task#1 (diverging keys $.Schemas[3], $.Schemas[8], $.Schemas[9], $.Schemas[13], $.Schemas[14]).

--- Cause 2 of 9: DescribeAvailablePatches serves synthesized monthly rollups, not the real patch catalog (page 1) ---
AWS: DescribeAvailablePatches returns the vendor patch catalog for the requested product, each entry a Patch {Id, ReleaseDate, Title, Description, ContentUrl, Vendor, ProductFamily, Product, Classification, MsrcSeverity, KbNumber, MsrcNumber, Language}. Smithy: com.amazonaws.ssm#Patch; ContentUrl is documented as 'The URL where more information can be obtained about the patch'. Recorded behavior: for Windows products the catalog entries are real Microsoft updates, e.g. Id 88879e50-8a32-4cef-ad64-bfe72d4b2d8f / KbNumber KB5044030 / ContentUrl https://support.microsoft.com/en-us/kb/5044030 / Product WindowsServer2025 / Classification SecurityUpdates / MsrcSeverity Critical / Title '2024-10 Cumulative Update for .NET Framework 3.5 and 4.8.1 for Microsoft server operating system version 24H2 for x64 (KB5044030)'.
Emulator: returns a page of 100 entries in which EVERY entry's ContentUrl diverges and none of the patch Ids AWS returns is present ($.Patches[0..99].ContentUrl plus ~160 $.Patches[Id="..."] keys all report missing). The replaced entries are generated per-release-month rollups of the form '<YYYY-MM> <Classification> for <Product> (KB<n>)' with a Description of the form '<Classification> published by Microsoft for <Product> in the <YYYY-MM> release.' and a ReleaseDate inside the emulator's current month. The per-patch identity (Id, KbNumber, Title, Description, ContentUrl, ReleaseDate) is the requirement; the specific ids and dates quoted here are examples drawn from the recording, not literals to hard-code.
Why: a patch-management client filters this catalog by KbNumber/Classification/MsrcSeverity and then feeds the resulting patch Ids into ApprovedPatches/RejectedPatches of a baseline. Against the emulator no real KB id is ever found, so every such selection comes back empty or selects a patch that does not exist in AWS, and ContentUrl never points at the vendor advisory.
Fix: the seeded patch-catalog state the DescribeAvailablePatches handler reads in the ssm service crate.
Traces: ssm-catalog-describe-available-patches#task#1.

--- Cause 3 of 9: DescribeAvailablePatches second page diverges the same way ---
AWS: the paginated continuation of the same catalog returns the next real patches, e.g. Id a1d52a4f-e584-46ee-8656-156317c0b809 / KB5006364 / Product WindowsServer2022 / Classification Updates / MsrcSeverity Unspecified, and Id 4afa72fc-a57f-4a29-aa10-89671470b9aa / KB5009470.
Emulator: the 12-entry continuation page again diverges on every ContentUrl ($.Patches[0..11].ContentUrl) and omits all ~50 of the patch Ids AWS returns on that page.
Why: the divergence is not confined to the first page, so even a client that paginates the whole catalog never observes the real patch set.
Fix: same seeded patch-catalog state and the DescribeAvailablePatches pagination path.
Traces: ssm-catalog-describe-available-patches#task#2.

--- Cause 4 of 9: DescribeEffectivePatchesForPatchBaseline returns the wrong effective patches and an incomplete PatchStatus ---
AWS: for a baseline the operation returns EffectivePatch {Patch, PatchStatus}, where PatchStatus is {DeploymentStatus, ComplianceLevel, ApprovalDate} (Smithy: com.amazonaws.ssm#PatchStatus). Recorded behavior: the first effective patch for the baseline under test is Id 4a56e378-4c48-4284-abb0-a36028f5dbde / KB2032276 / Classification Updates with PatchStatus {DeploymentStatus EXPLICIT_APPROVED, ComplianceLevel UNSPECIFIED} - i.e. a patch the baseline's ApprovedPatches names, and a PatchStatus that carries ComplianceLevel.
Emulator: returns a different patch at position 0 (Id 69e38aa3-5145-449f-ac7e-f01c3209d9cf / KB976932 / Classification ServicePacks) with PatchStatus {DeploymentStatus EXPLICIT_REJECTED} and NO ComplianceLevel member at all; positions 1-4 diverge likewise. So both the membership of the effective-patch list and the completeness of each PatchStatus are wrong.
Why: a client reads this to decide whether a specific KB will be installed on a node. Against the emulator the explicitly approved patch is reported absent and a rejected one takes its place, and code that reads PatchStatus.ComplianceLevel gets nothing instead of the baseline's compliance severity.
Fix: the DescribeEffectivePatchesForPatchBaseline handler's baseline-rule evaluation and its PatchStatus serializer, plus the seeded patch catalog it resolves against.
Traces: ssm-create-patch-baseline-and-inspect-patches#task#3 (keys $.EffectivePatches[0..4]).

--- Cause 5 of 9: DescribeEffectivePatchesForPatchBaseline on a freshly created baseline serves synthesized patches with synthesized approval dates ---
AWS: a newly created baseline's effective patches are the real catalog entries filtered by the baseline's rules, e.g. Id 11689671-f219-4480-bcd5-d2d4dbd5a6b6 / KB972455 / Title 'Windows Server Update Services 3.0 SP2 (KB972455)' / ReleaseDate in 2009, with PatchStatus {DeploymentStatus APPROVED, ComplianceLevel UNSPECIFIED, ApprovalDate} where ApprovalDate is derived from the patch's ReleaseDate plus the rule's ApproveAfterDays.
Emulator: serves the synthesized monthly rollups again (e.g. Id e9048fa4-99be-9e2a-4ead-78ee95084951, Title '2026-12 ServicePacks for Windows7 (KB5230200)', Description 'ServicePacks published by Microsoft for Windows7 in the 2026-12 release.', MsrcSeverity Important) with a ReleaseDate in the emulator's current month, and an ApprovalDate computed off that synthetic release date; every entry's ContentUrl diverges ($.EffectivePatches[0..11].Patch.ContentUrl) and entries 0-3 are wholly different patches.
Why: ApproveAfterDays semantics cannot be observed at all - every patch looks like it was released this month, so a rule intended to approve only patches older than N days approves everything (or nothing) regardless of the real release dates.
Fix: same seeded patch-catalog state; the ApprovalDate computation in the DescribeEffectivePatchesForPatchBaseline handler must key off the catalog's real ReleaseDate.
Traces: ssm-describe-effective-patches-for-new-baseline#task#2.

--- Cause 6 of 9: the seeded record for a patch Id AWS does return carries the wrong Description and ReleaseDate ---
AWS: patch Id 4a56e378-4c48-4284-abb0-a36028f5dbde has Title 'Security Update for Windows 7 for x64-based Systems (KB2032276)', Classification Updates, and the Description beginning 'A security issue has been identified that could allow an unauthenticated remote attacker to compromise your system and gain control over it.'
Emulator: serves that same Id and Title but with a different ReleaseDate and a substituted Description beginning 'A security issue has been identified in a Microsoft software product that could affect your system.' - so even where the patch identity is reproduced, the per-patch fields are placeholder text rather than the vendor's.
Why: a client that reads Patch.Description or ReleaseDate (for reporting, or to drive age-based approval) gets boilerplate and a wrong date for a patch it correctly located by Id.
Fix: the seeded patch-catalog records in the ssm service crate's state.
Traces: ssm-patch-baseline-create-describe-effective-delete#task#3 (keys $.EffectivePatches[0], $.EffectivePatches[1]).

--- Cause 7 of 9: ListDocuments serves Amazon-owned documents with placeholder metadata ---
AWS: each DocumentIdentifier carries CreatedDate, DocumentFormat (JSON or YAML), SchemaVersion, Categories, TargetType, Author, Description, ReviewStatus and PlatformTypes for the Amazon-owned document. Smithy: com.amazonaws.ssm#DocumentIdentifier; TargetType pattern ^\/[\w\.\-\:\/]*$; DocumentFormat enum JSON|YAML. Recorded behavior: e.g. AWS-ArchiveEBSVolumeSnapshots has CreatedDate 1678809869.689, DocumentFormat YAML, Categories ['InstanceManagement'], TargetType '/AWS::EC2::Volume'; AWS-ApplyPatchBaseline has SchemaVersion '1.2'; AWS-InstallAmazonECSAgent has its own DocumentType and SchemaVersion; AWS-HelloWorldChangeTemplate carries Author, Description and ReviewStatus.
Emulator: for essentially every Amazon-owned document it reports CreatedDate 1451606400 (a single fixed epoch reused for all of them), DocumentFormat 'JSON' where the document is YAML, omits Categories and TargetType entirely, and reports a wrong SchemaVersion (e.g. '2.2' for AWS-ApplyPatchBaseline where AWS reports '1.2'); PlatformTypes membership also differs for several documents. Hundreds of per-document keys diverge in one response.
Why: console-style clients group the document catalog by Categories and filter it by TargetType and PlatformTypes; with those absent or wrong the catalog cannot be browsed or filtered, and a client that fetches a document expecting YAML parses it as the wrong format.
Fix: the seeded Amazon-owned document catalog and the DocumentIdentifier serializer in the ListDocuments handler.
Traces: ssm-catalog-list-documents#task#1.

--- Cause 8 of 9: ListDocumentVersions reports the wrong CreatedDate for an Amazon-owned document version ---
AWS: recorded behavior only - the version record for AWS-ApplyAnsiblePlaybooks has CreatedDate 1758834443.39.
Emulator: reports 1568312907.315 for the same document and version, i.e. the per-document seed date does not match the date AWS reports.
Why: a client that compares a cached document's CreatedDate against the catalog to decide whether to re-fetch sees a version that never matches.
Fix: the seeded document-version records behind the ListDocumentVersions handler.
Traces: ssm-catalog-list-document-versions#task#9.

--- Cause 9 of 9: GetParameter on a public AMI parameter reports DataType 'text' instead of 'aws:ec2:image' ---
AWS: public /aws/service parameters whose value is an AMI id are typed aws:ec2:image. Smithy: com.amazonaws.ssm#Parameter member DataType (target ParameterDataType, length 0..128), documented as 'The data type of the parameter, such as text, aws:ec2:image, or json. The default is text.' Recorded behavior: resolving the Debian/Ubuntu/minimal-Amazon-Linux AMI parameters returns Parameter.DataType 'aws:ec2:image'.
Emulator: returns DataType 'text' for the same parameter, i.e. the seeded public parameter is stored with the default type rather than the image type.
Why: a client that branches on DataType to decide whether a parameter value is an AMI id (and therefore whether it must be revalidated against EC2) treats an image parameter as free text, and CloudFormation-style resolution of an aws:ec2:image parameter cannot be distinguished from a plain string parameter.
Fix: the seeded /aws/service public-parameter records in the ssm service crate's parameter state - the AMI-id namespaces must be stored with DataType aws:ec2:image.
Traces: ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids#task#2.

## Evidence
All nine causes are status 200 -> 200 body mismatches reported by the wire replay of trace set simparity-wire-aws-v1 (409 fixtures, 2369 steps, 57 mismatched).

Cause 1 - ssm-catalog-get-inventory-schema#task#1, GetInventorySchema: $.Schemas[8] expected {TypeName 'AWS:PatchSummary', Version '1.0', Attributes [PatchGroup, BaselineId, SnapshotId, OwnerInformation, InstalledCount, InstalledPendingRebootCount, InstalledOtherCount, InstalledRejectedCount, NotApplicableCount, UnreportedNotApplicableCount, MissingCount, FailedCount, AvailableSecurityUpdateCount, OperationType, OperationStartTime, OperationEndTime, InstallOverrideList, RebootOption, LastNoRebootInstallOperationTime, ExecutionId, NonCompliantSeverity, SecurityNonCompliantCount, CriticalNonCompliantCount, OtherNonCompliantCount]}, got {TypeName 'AWS:PatchCompliance', Version '1.0', Attributes [Title, KBId, Classification, Severity, State, InstalledTime]}. Also diverging: $.Schemas[3], $.Schemas[9], $.Schemas[13], $.Schemas[14].

Cause 2 - ssm-catalog-describe-available-patches#task#1, DescribeAvailablePatches: $.Patches[0..99].ContentUrl all diverge and ~160 $.Patches[Id="..."] selectors report 'missing'. Example expected entry: {Id '88879e50-8a32-4cef-ad64-bfe72d4b2d8f', KbNumber 'KB5044030', ContentUrl 'https://support.microsoft.com/en-us/kb/5044030', Product 'WindowsServer2025', Classification 'SecurityUpdates', MsrcSeverity 'Critical', ReleaseDate 1730480400.0, Title '2024-10 Cumulative Update for .NET Framework 3.5 and 4.8.1 for Microsoft server operating system version 24H2 for x64 (KB5044030)'} - got: absent.

Cause 3 - ssm-catalog-describe-available-patches#task#2, DescribeAvailablePatches: $.Patches[0..11].ContentUrl diverge; ~50 expected Ids missing, e.g. {Id 'a1d52a4f-e584-46ee-8656-156317c0b809', KbNumber 'KB5006364', Product 'WindowsServer2022', Classification 'Updates'}.

Cause 4 - ssm-create-patch-baseline-and-inspect-patches#task#3, DescribeEffectivePatchesForPatchBaseline: $.EffectivePatches[0] expected {Patch {Id '4a56e378-4c48-4284-abb0-a36028f5dbde', KbNumber 'KB2032276', Classification 'Updates'}, PatchStatus {DeploymentStatus 'EXPLICIT_APPROVED', ComplianceLevel 'UNSPECIFIED'}}, got {Patch {Id '69e38aa3-5145-449f-ac7e-f01c3209d9cf', KbNumber 'KB976932', Classification 'ServicePacks'}, PatchStatus {DeploymentStatus 'EXPLICIT_REJECTED'}} - note ComplianceLevel absent. $.EffectivePatches[1..4] diverge likewise.

Cause 5 - ssm-describe-effective-patches-for-new-baseline#task#2, DescribeEffectivePatchesForPatchBaseline: $.EffectivePatches[0] expected {Patch {Id '11689671-f219-4480-bcd5-d2d4dbd5a6b6', KbNumber 'KB972455', Title 'Windows Server Update Services 3.0 SP2 (KB972455)', ReleaseDate 1251219600.0}, PatchStatus {DeploymentStatus 'APPROVED', ComplianceLevel 'UNSPECIFIED', ApprovalDate 1251824400.0}}, got {Patch {Id 'e9048fa4-99be-9e2a-4ead-78ee95084951', KbNumber 'KB5230200', Title '2026-12 ServicePacks for Windows7 (KB5230200)', Description 'ServicePacks published by Microsoft for Windows7 in the 2026-12 release.', MsrcSeverity 'Important', ReleaseDate 1796752800}, PatchStatus {DeploymentStatus 'APPROVED', ComplianceLevel 'UNSPECIFIED', ApprovalDate 1797357600}}. $.EffectivePatches[0..11].Patch.ContentUrl all diverge.

Cause 6 - ssm-patch-baseline-create-describe-effective-delete#task#3, DescribeEffectivePatchesForPatchBaseline: same Patch Id '4a56e378-4c48-4284-abb0-a36028f5dbde' and Title, but expected ReleaseDate 1409677200.0 / Description 'A security issue has been identified that could allow an unauthenticated remote attacker to compromise your system and gain control over it. ...', got ReleaseDate 1279040400 / Description 'A security issue has been identified in a Microsoft software product that could affect your system. ...'.

Cause 7 - ssm-catalog-list-documents#task#1, ListDocuments: e.g. $.DocumentIdentifiers[Name="AWS-ArchiveEBSVolumeSnapshots"].CreatedDate expected 1678809869.689, got 1451606400; .DocumentFormat expected 'YAML', got 'JSON'; .Categories expected ['InstanceManagement'], got None; .TargetType expected '/AWS::EC2::Volume', got None. $.DocumentIdentifiers[Name="AWS-ApplyPatchBaseline"].SchemaVersion expected '1.2', got '2.2'. Several hundred further per-document keys (CreatedDate / DocumentFormat / Categories / TargetType / SchemaVersion / PlatformTypes / Author / Description / ReviewStatus / DocumentType) diverge in the same response.

Cause 8 - ssm-catalog-list-document-versions#task#9, ListDocumentVersions: $.DocumentVersions[Name="AWS-ApplyAnsiblePlaybooks"].CreatedDate expected 1758834443.39, got 1568312907.315.

Cause 9 - ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids#task#2, GetParameter: $.Parameter.DataType expected 'aws:ec2:image', got 'text'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture ssm-catalog-get-inventory-schema, step task#1 - call GetInventorySchema with no TypeName and compare $.Schemas[3], [8], [9], [13], [14]; AWS:PatchSummary is absent.
3. Causes 2-3: replay fixture ssm-catalog-describe-available-patches, steps task#1 and task#2 - call DescribeAvailablePatches for the Windows products and look up any expected patch by Id (e.g. 88879e50-8a32-4cef-ad64-bfe72d4b2d8f, a1d52a4f-e584-46ee-8656-156317c0b809); none is present and every ContentUrl differs.
4. Cause 4: replay fixture ssm-create-patch-baseline-and-inspect-patches, step task#3 - create the baseline, then DescribeEffectivePatchesForPatchBaseline and read $.EffectivePatches[0].PatchStatus; DeploymentStatus is EXPLICIT_REJECTED and ComplianceLevel is absent.
5. Cause 5: replay fixture ssm-describe-effective-patches-for-new-baseline, step task#2 - the effective patches are '<YYYY-MM> <Classification> for <Product> (KB<n>)' rollups dated in the current month.
6. Cause 6: replay fixture ssm-patch-baseline-create-describe-effective-delete, step task#3 - look up patch Id 4a56e378-4c48-4284-abb0-a36028f5dbde and compare its Description and ReleaseDate.
7. Cause 7: replay fixture ssm-catalog-list-documents, step task#1 - call ListDocuments with Owner=Amazon and read CreatedDate / DocumentFormat / Categories / TargetType on any entry.
8. Cause 8: replay fixture ssm-catalog-list-document-versions, step task#9 - ListDocumentVersions for AWS-ApplyAnsiblePlaybooks and compare CreatedDate.
9. Cause 9: replay fixture ssm-debian-ubuntu-and-minimal-amazon-linux-ami-parameters-resolve-to-image-ids, step task#2 - GetParameter on the public AMI parameter and read $.Parameter.DataType.
