// SPDX-License-Identifier: CC0-1.0

//! The PUBLIC Amazon FPGA Image catalog a fresh account can already see.
//!
//! "Describes the Amazon FPGA Images (AFIs) available to you. These include public AFIs,
//! private AFIs that you own, and AFIs owned by other Amazon Web Services accounts for which
//! you have load permissions" (`DescribeFpgaImages`): the FIRST of those three is a catalog no
//! account created and no EC2 operation creates — an AFI published under an owner alias
//! ("possible values include `self`, `amazon`, and `aws-marketplace`", `FpgaImage$OwnerAlias`)
//! and loadable by every account. So it is part of a fresh account's state the same way the
//! public AMIs Amazon publishes are ([`super::published_image_specs`]) and the way its default
//! VPC is: an account that has created no AFI of its own still resolves an AFI id out of this
//! catalog, which is what `Owners=["amazon"]` and `Owners=["aws-marketplace"]` narrow to and
//! what a later `FpgaImageIds` lookup resolves.
//!
//! Every row is stored as the AFI record every other writer of one stores
//! ([`super::FpgaImageRecord`]), so one reading of an AFI serves the catalog and the account's
//! own images alike: the ids are minted by the store, `Public` is DERIVED from the `all` load
//! permission each row carries ([`super::fpga_image_is_public`]) rather than stored beside it,
//! and the state is the one the clock has reached — a published AFI is offered for use, so its
//! bitstream was built before it was published and the row is `available` from the moment the
//! catalog is seeded.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;
use crate::ops::types::PciId;

/// The `FpgaImage$OwnerAlias` of an AFI AMAZON publishes: "an Amazon Web Services owner alias
/// (valid values are `amazon` | `aws-marketplace`)" (`DescribeFpgaImagesRequest$Owners`), which
/// is also one of the values `FpgaImage$OwnerAlias` reports.
pub const FPGA_IMAGE_OWNER_ALIAS_AMAZON: &str = "amazon";

/// The `FpgaImage$OwnerAlias` of an AFI listed in AWS Marketplace, the other alias of that
/// same pair.
pub const FPGA_IMAGE_OWNER_ALIAS_AWS_MARKETPLACE: &str = "aws-marketplace";

/// The account the catalog's `amazon`-aliased AFIs are owned by: the account this emulator
/// publishes Amazon-owned catalog resources under ([`AMAZON_IMAGE_OWNER_ID`], which its public
/// AMIs carry), so one publisher account serves both catalogs rather than two.
pub const AMAZON_FPGA_IMAGE_OWNER_ID: &str = AMAZON_IMAGE_OWNER_ID;

/// The account the catalog's `aws-marketplace`-aliased AFIs are owned by.
///
/// CHOSEN: an AFI's `OwnerId` is "the ID of the Amazon Web Services account that owns the AFI"
/// (`FpgaImage$OwnerId`) whatever alias it carries, and AWS publishes no account id for the
/// vendors whose AFIs it lists — so the catalog's Marketplace rows carry one account of their
/// own, distinct from the Amazon publishing account above, which is what makes the two aliases
/// two owners here as they are in AWS's own catalog.
pub const AWS_MARKETPLACE_FPGA_IMAGE_OWNER_ID: &str = "679593333241";

/// The instance types a published AFI of this catalog is loadable onto: "the instance types
/// supported by the AFI" (`FpgaImage$InstanceTypes`) — the sizes of the one instance family
/// Amazon EC2 offers FPGAs on, which is the family an AFI is built for.
const PUBLISHED_FPGA_INSTANCE_TYPES: &[&str] = &["f1.2xlarge", "f1.4xlarge", "f1.16xlarge"];

/// The PCI bus identity a published AFI reports: "information about the PCI bus"
/// (`FpgaImage$PciId`) — the vendor, device and subsystem ids the FPGA shell presents an AFI
/// to the guest's PCI bus under, which is how a program inside the instance finds the card
/// the AFI was loaded onto. One identity for the whole catalog, because it is a fact of the
/// SHELL rather than of any one design.
const PUBLISHED_FPGA_PCI_ID: PublishedPciId = PublishedPciId {
    vendor_id: "0x1d0f",
    device_id: "0xf000",
    subsystem_id: "0x1d51",
    subsystem_vendor_id: "0xfedd",
};

/// One AFI's PCI bus identity as this catalog writes it, before it becomes the modelled
/// [`PciId`].
#[derive(Debug, Clone, Copy)]
struct PublishedPciId {
    vendor_id: &'static str,
    device_id: &'static str,
    subsystem_id: &'static str,
    subsystem_vendor_id: &'static str,
}

/// One row of the published AFI catalog: what the row publishes about the design, beside the
/// owner it is published by. Everything else — the ids, the state and the load permission that
/// makes it public — is derived by the writer below, so no row can disagree with another about
/// what being published means.
#[derive(Debug, Clone, Copy)]
pub struct PublishedFpgaImageSpec {
    /// "The name of the AFI" (`FpgaImage$Name`).
    pub name: &'static str,
    /// "The description of the AFI" (`FpgaImage$Description`).
    pub description: &'static str,
    /// "The ID of the Amazon Web Services account that owns the AFI" (`FpgaImage$OwnerId`).
    pub owner_id: &'static str,
    /// "The alias of the AFI owner" (`FpgaImage$OwnerAlias`).
    pub owner_alias: &'static str,
    /// "The version of the Amazon Web Services Shell that was used to create the bitstream"
    /// (`FpgaImage$ShellVersion`).
    pub shell_version: &'static str,
    /// "The product codes for the AFI" (`FpgaImage$ProductCodes`): what a listed AFI is billed
    /// through, and none at all for one published at no charge.
    pub product_codes: &'static [&'static str],
    /// "Indicates whether data retention support is enabled for the AFI"
    /// (`FpgaImage$DataRetentionSupport`).
    pub data_retention_support: bool,
    /// "The date and time the AFI was created" (`FpgaImage$CreateTime`), as the ISO 8601 UTC
    /// rendering the wire carries — the instant the design was published.
    pub create_time: &'static str,
    /// "The time of the most recent update to the AFI" (`FpgaImage$UpdateTime`).
    pub update_time: &'static str,
}

/// The `marketplace` member of the modelled `ProductCodeValues`: the kind of product code an
/// AFI billed through AWS Marketplace carries, its other member belonging to a retired
/// billing channel.
const PUBLISHED_PRODUCT_CODE_TYPE: &str = "marketplace";

/// The public AFIs a fresh account can already see, in the order they are published.
///
/// The rows differ along what a client reading the catalog chooses between: the publisher
/// (both aliases `Owners` accepts), whether the AFI is billed through a Marketplace product
/// code, whether its design supports data retention, and which Shell version its bitstream was
/// built against — so picking a source AFI to copy, or one to inspect the load permissions of,
/// is a choice the catalog poses rather than one only a test does.
///
/// The designs named here are this emulator's own catalog: AWS publishes the AFI ids of its
/// example designs per Region rather than as a list, so what is fixed is the SHAPE of a
/// published AFI — public, owned by a publisher under an alias, `available`, built against a
/// Shell version and loadable on the FPGA instance family — and the ids are minted by the store
/// like every other id of this service.
pub fn published_fpga_image_specs() -> Vec<PublishedFpgaImageSpec> {
    vec![
        PublishedFpgaImageSpec {
            name: "cl_hello_world",
            description: "Amazon FPGA Developer Kit hello-world example AFI",
            owner_id: AMAZON_FPGA_IMAGE_OWNER_ID,
            owner_alias: FPGA_IMAGE_OWNER_ALIAS_AMAZON,
            shell_version: "0x04261818",
            product_codes: &[],
            data_retention_support: false,
            create_time: "2024-04-18T17:22:03.000Z",
            update_time: "2024-04-18T17:22:03.000Z",
        },
        PublishedFpgaImageSpec {
            name: "cl_dram_dma",
            description: "Amazon FPGA Developer Kit DRAM DMA example AFI",
            owner_id: AMAZON_FPGA_IMAGE_OWNER_ID,
            owner_alias: FPGA_IMAGE_OWNER_ALIAS_AMAZON,
            shell_version: "0x04261818",
            product_codes: &[],
            data_retention_support: true,
            create_time: "2024-04-18T17:41:55.000Z",
            update_time: "2024-06-02T09:14:27.000Z",
        },
        PublishedFpgaImageSpec {
            name: "video-transcode-accelerator",
            description: "Hardware-accelerated video transcoding AFI listed in AWS Marketplace",
            owner_id: AWS_MARKETPLACE_FPGA_IMAGE_OWNER_ID,
            owner_alias: FPGA_IMAGE_OWNER_ALIAS_AWS_MARKETPLACE,
            shell_version: "0x071417d3",
            product_codes: &["c6gf2qkx1xkvxpqtd9n0xb1ym"],
            data_retention_support: false,
            create_time: "2025-02-11T11:05:19.000Z",
            update_time: "2025-02-11T11:05:19.000Z",
        },
    ]
}

impl ComAmazonawsEc2Amazonec2State {
    /// Give the store the public AFIs of [`published_fpga_image_specs`], and answer their ids.
    ///
    /// Each row is stored as the record every writer of an AFI stores, with the ids minted by
    /// this store's own mint, the `all` group in its load permissions — which is what makes
    /// `Public` true for it ([`fpga_image_is_public`]) and what
    /// `DescribeFpgaImageAttribute`'s `loadPermission` reports — and an outcome the clock has
    /// already reached, a published AFI being one that is offered for use rather than one
    /// whose bitstream is still being built.
    ///
    /// Bounded by the same ceiling a create is ([`MAX_FPGA_IMAGES`]), and the bytes of each
    /// row are charged against the store's budget by the ONE definition of that charge
    /// ([`fpga_image_payload_bytes`]), so the removal path gives back exactly what seeding
    /// took.
    pub fn insert_published_fpga_images(&mut self) -> Vec<String> {
        let mut inserted = Vec::new();
        for spec in published_fpga_image_specs() {
            if self.fpga_images.len() >= MAX_FPGA_IMAGES {
                break;
            }
            inserted.push(self.insert_published_fpga_image(&spec));
        }
        inserted
    }

    /// Store one published AFI and answer its `FpgaImageId`.
    fn insert_published_fpga_image(&mut self, spec: &PublishedFpgaImageSpec) -> String {
        let fpga_image_id = self.next_id(FPGA_IMAGE_ID_PREFIX);
        let fpga_image_global_id = self.next_id(FPGA_IMAGE_GLOBAL_ID_PREFIX);
        let payload_bytes = fpga_image_payload_bytes(
            &[],
            Some(spec.name),
            Some(spec.description),
            &[],
            None,
        );
        let record = FpgaImageRecord {
            view: FpgaImage {
                fpga_image_id: Some(fpga_image_id.clone()),
                fpga_image_global_id: Some(fpga_image_global_id),
                name: Some(spec.name.to_string()),
                description: Some(spec.description.to_string()),
                create_time: parse_iso8601_timestamp(Some(spec.create_time)),
                update_time: parse_iso8601_timestamp(Some(spec.update_time)),
                owner_id: Some(spec.owner_id.to_string()),
                owner_alias: Some(spec.owner_alias.to_string()),
                // DERIVED from the load permissions on every read
                // ([`fpga_image_is_public`]), so the member a report carries cannot disagree
                // with the permissions `DescribeFpgaImageAttribute` reports for the same AFI.
                public: None,
                product_codes: Some(
                    spec.product_codes
                        .iter()
                        .map(|product_code_id| ProductCode {
                            product_code_id: Some((*product_code_id).to_string()),
                            product_code_type: Some(PUBLISHED_PRODUCT_CODE_TYPE.to_string()),
                        })
                        .collect(),
                ),
                // "Any tags assigned to the AFI" (`FpgaImage$Tags`): a published AFI is not
                // this account's resource, so this account has tagged none of them.
                tags: Some(Vec::new()),
                data_retention_support: Some(spec.data_retention_support),
                shell_version: Some(spec.shell_version.to_string()),
                pci_id: Some(PciId {
                    device_id: Some(PUBLISHED_FPGA_PCI_ID.device_id.to_string()),
                    vendor_id: Some(PUBLISHED_FPGA_PCI_ID.vendor_id.to_string()),
                    subsystem_id: Some(PUBLISHED_FPGA_PCI_ID.subsystem_id.to_string()),
                    subsystem_vendor_id: Some(
                        PUBLISHED_FPGA_PCI_ID.subsystem_vendor_id.to_string(),
                    ),
                }),
                instance_types: Some(
                    PUBLISHED_FPGA_INSTANCE_TYPES
                        .iter()
                        .map(|instance_type| (*instance_type).to_string())
                        .collect(),
                ),
                // Derived from `resolved_at` and `outcome` on every read.
                state: None,
            },
            // "Indicates whether the AFI is public" is the `all` group in its load
            // permissions, and a published AFI is loadable by every account: that is what
            // publishing one means.
            load_permissions: vec![LoadPermission {
                user_id: None,
                group: Some(EXECUTABLE_BY_ALL.to_string()),
            }],
            // A published AFI is offered for use, so nothing is owed on it: its bitstream was
            // built before it was published, and the instant it settled has passed by the
            // time anything can read it.
            resolved_at: Instant::now(),
            outcome: FpgaImageOutcome::Available,
            payload_bytes,
        };
        self.add_stored_bytes(payload_bytes);
        self.fpga_images.insert(fpga_image_id.clone(), record);
        fpga_image_id
    }
}
