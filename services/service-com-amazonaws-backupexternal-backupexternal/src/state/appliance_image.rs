// SPDX-License-Identifier: CC0-1.0

//! The IMAGE a created appliance is deployed from, and how it is addressed.
//!
//! `CreateApplianceOutput$Image` is "The appliance image to deploy: the Amazon Machine Image
//! (AMI) ID for an `EC2` appliance, or the URL to download the Open Virtual Appliance (OVA)
//! image for a `VMWARE` appliance", so what the member carries is decided by the appliance's
//! `EnvironmentType` and by nothing of the request besides it. It is minted ONCE, when the
//! appliance is created, and held on the record ([`ApplianceImage`]): `CreateAppliance`, a
//! repeat of that create under one `ClientToken` and `GetActivationCredentials` all report the
//! same image information, because all three read it out of that one record.
//!
//! An `EC2` appliance's image is the machine image this service PUBLISHES for a Region — one
//! image per Region, which every appliance of that Region boots — so its identifier is derived
//! from the Region.
//!
//! A `VMWARE` appliance's image is downloaded rather than named, so the member carries an
//! address, and an address this emulator reports for a caller to fetch later is presigned back
//! to THIS emulator (the same rule `GetAgentDownload` follows for the agent installer it
//! publishes) rather than pointing at a host only AWS serves.

use super::*;

/// The `EnvironmentType` whose appliance boots an Amazon Machine Image, out of the
/// vocabulary `ApplianceEnvironmentType` publishes (`EC2 | VMWARE`, as
/// `crate::ops::types::APPLIANCE_ENVIRONMENT_TYPE_VALUES` carries it).
pub const ENVIRONMENT_TYPE_EC2: &str = "EC2";

/// The `EnvironmentType` whose appliance downloads an Open Virtual Appliance image. See
/// [`ENVIRONMENT_TYPE_EC2`].
pub const ENVIRONMENT_TYPE_VMWARE: &str = "VMWARE";

/// What the image artifacts of this service are published under.
const IMAGE_PATH_PREFIX: &str = "/appliance-images";

/// The file name an appliance's Open Virtual Appliance image is downloaded as.
const OVA_IMAGE_NAME: &str = "aws-backup-appliance.ova";

/// The file name of the root certificate the Open Virtual Appliance images this service
/// publishes are signed under.
const OVA_ROOT_CERTIFICATE_NAME: &str = "aws-backup-appliance-ova-root-certificate.pem";

/// How long the presigned address of an appliance image artifact stays usable.
///
/// The model publishes no validity for either member that carries one
/// (`CreateApplianceOutput$Image` for a `VMWARE` appliance, and
/// `CreateApplianceOutput$AwsOvaImageRootCertificateDownloadUrl`), so this span is the
/// emulator's own: the address is minted once with the appliance and reported by every later
/// read of it, so it is issued for the longest span the emulator's signer admits rather than
/// for a window that would close while the appliance is still being deployed.
const IMAGE_URL_VALIDITY: Duration = ::smithy_server_runtime::MAX_SIGNED_URL_EXPIRY;

/// The image an appliance is deployed from, as stored.
///
/// Both members the model declares for it, so the one record answers every operation that
/// reports the appliance's image information.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplianceImage {
    /// `Image`: the AMI id of the machine image an `EC2` appliance boots, or the download
    /// address of the Open Virtual Appliance image another environment's appliance deploys.
    pub image: String,
    /// `AwsOvaImageRootCertificateDownloadUrl`: the download address of the root certificate
    /// that Open Virtual Appliance image is signed under, and `None` for an appliance that
    /// downloads no such image and therefore has no certificate to verify one with.
    pub root_certificate_download_url: Option<String>,
}

impl ApplianceImage {
    /// The image an appliance of `environment_type` in `region`, created under
    /// `appliance_arn`, is deployed from.
    ///
    /// `EnvironmentType` is `@required` and enumerated, so only the two values the model
    /// carries reach here; everything that is not the `EC2` one is deployed from the Open
    /// Virtual Appliance image, which is what the other value names.
    #[must_use]
    pub fn minted(
        ctx: &::smithy_server_runtime::OperationContext<'_>,
        environment_type: &str,
        region: &str,
        appliance_arn: &str,
    ) -> Self {
        if environment_type == ENVIRONMENT_TYPE_EC2 {
            return Self {
                image: machine_image_id(region),
                root_certificate_download_url: None,
            };
        }
        Self {
            image: signed_image_address(
                ctx,
                &format!(
                    "{IMAGE_PATH_PREFIX}/appliance/{}/{OVA_IMAGE_NAME}",
                    image_scope(appliance_arn)
                ),
            ),
            // One certificate signs every Open Virtual Appliance image this service
            // publishes, so the address is the service's rather than one appliance's.
            root_certificate_download_url: Some(signed_image_address(
                ctx,
                &format!("{IMAGE_PATH_PREFIX}/{OVA_ROOT_CERTIFICATE_NAME}"),
            )),
        }
    }
}

/// The identifier of the machine image this service publishes for `region`.
///
/// An AMI id is `ami-` followed by lowercase hexadecimal, so the identifier is the Region's
/// own digest rendered that way: ONE image per Region, which is what the member names ("the
/// Amazon Machine Image (AMI) ID for an `EC2` appliance"), stable for as long as the Region
/// is the same and different for every other Region.
///
/// The digest is the maintained cryptography library's SHA-256 over the Region, taken to the
/// width a modern AMI id carries ([`MACHINE_IMAGE_ID_WIDTH`]).
#[must_use]
pub fn machine_image_id(region: &str) -> String {
    let digest = ::ring::digest::digest(
        &::ring::digest::SHA256,
        format!("{MACHINE_IMAGE_SCOPE}{region}").as_bytes(),
    );
    let mut rendered = ::hex::encode(digest.as_ref());
    rendered.truncate(MACHINE_IMAGE_ID_WIDTH);
    format!("{MACHINE_IMAGE_PREFIX}{rendered}")
}

/// What every AMI id opens with.
const MACHINE_IMAGE_PREFIX: &str = "ami-";

/// How many hexadecimal digits the identifier carries after [`MACHINE_IMAGE_PREFIX`]: the
/// width of a modern AMI id.
const MACHINE_IMAGE_ID_WIDTH: usize = 17;

/// What the machine-image digest is taken over beside the Region, so the identifier of this
/// service's image cannot collide with a digest anything else in this emulator takes of the
/// same Region.
const MACHINE_IMAGE_SCOPE: &str = "backup-external:appliance-image:";

/// The appliance an image address is scoped by: the identifier its `ApplianceArn` ends with,
/// which carries no character a path segment has to escape (`[a-zA-Z0-9-]{36}`).
#[must_use]
fn image_scope(appliance_arn: &str) -> &str {
    ::service_common::arn::resource_id_of_type(appliance_arn, APPLIANCE_RESOURCE_TYPE)
        .unwrap_or(appliance_arn)
}

/// `path`, query-signed by the emulator's own signer so the address a caller follows later
/// leads back to THIS emulator rather than to a host only AWS serves.
///
/// Nothing about a stored appliance identifier or this emulator's own endpoint makes a
/// request unsignable, so the fallback is unreachable in practice; it names the same address
/// on the same endpoint, just without a signature.
#[must_use]
fn signed_image_address(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    path: &str,
) -> String {
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::http::Method::GET,
        ctx.identity().signing_name(),
        path,
    );
    match ctx.url_signer().sign(request, IMAGE_URL_VALIDITY) {
        Ok(signed) => signed.as_str().to_string(),
        Err(_) => format!("{}{path}", ctx.endpoint().as_str().trim_end_matches('/')),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the image an `EC2` appliance is deployed from is an AMI id — `ami-` and
    /// lowercase hexadecimal — published per Region, and the same Region always names the
    /// same image.
    ///
    /// The rows differ along the Region: the Region a request carrying no credential scope
    /// falls back to, and Regions of other partitions and widths.
    #[test]
    fn the_machine_image_of_a_region_is_an_ami_id_of_that_region() {
        let regions = [
            DEFAULT_REGION,
            "us-west-2",
            "eu-central-1",
            "ap-southeast-4",
            "cn-north-1",
        ];
        let mut seen: Vec<String> = Vec::new();
        for region in regions {
            let id = machine_image_id(region);
            let digits = id
                .strip_prefix(MACHINE_IMAGE_PREFIX)
                .unwrap_or_else(|| panic!("case {region:?}: expected an ami- id, got {id:?}"));
            assert_eq!(
                digits.len(),
                MACHINE_IMAGE_ID_WIDTH,
                "case {region:?}: expected {MACHINE_IMAGE_ID_WIDTH} digits, got {id:?}"
            );
            assert!(
                digits
                    .chars()
                    .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase()),
                "case {region:?}: an AMI id carries lowercase hexadecimal, got {id:?}"
            );
            assert_eq!(
                id,
                machine_image_id(region),
                "case {region:?}: one Region names one image"
            );
            assert!(
                !seen.contains(&id),
                "case {region:?}: each Region publishes its own image, got {id:?} twice"
            );
            seen.push(id);
        }
    }

    /// RULE: the vocabulary this module names the two environments by is the model's own.
    #[test]
    fn the_named_environments_are_the_modelled_ones() {
        for environment_type in [ENVIRONMENT_TYPE_EC2, ENVIRONMENT_TYPE_VMWARE] {
            assert!(
                crate::ops::types::APPLIANCE_ENVIRONMENT_TYPE_VALUES.contains(&environment_type),
                "the model's vocabulary must carry {environment_type:?}"
            );
        }
        assert_eq!(
            crate::ops::types::APPLIANCE_ENVIRONMENT_TYPE_VALUES.len(),
            2,
            "the model declares exactly the two environments this module decides between, got \
             {:?}",
            crate::ops::types::APPLIANCE_ENVIRONMENT_TYPE_VALUES
        );
    }
}
