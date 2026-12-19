// SPDX-License-Identifier: CC0-1.0

//! `GetBlueprints` — the CONTENT a published image carries: the friendly name, the
//! catalog copy, the release of the software the image installs and the end-user
//! licence agreement published for it.
//!
//! The rule under test, from the members' own documentation
//! (`smithy_query(query="shape",shape="Blueprint")`): `name` is "The friendly name
//! of the blueprint", `description` "The description of the blueprint", `version`
//! "The version number of the operating system, application, or stack" and
//! `licenseUrl` "The end-user license agreement URL for the image or blueprint".
//! Every one of those is PUBLISHED DATA about that image, so each row reports what
//! the service publishes for THAT image — the product's own spelling of its name,
//! the copy published for the image (shared across a product tier only where one
//! copy is published for the tier, and then naming the image it is reported for),
//! the release of the software the image installs, and the agreement document
//! served for it on whichever of AWS's licence hosts publishes it — never a value
//! rendered from the row's id, name or `type`.
//!
//! The rows below span what the rule generalises over: an application image offered
//! under the service's own terms, both editions of one product tier (one copy, two
//! licence forms), a Windows operating-system release published by build date, the
//! current Amazon Linux release published by its own release string, and a
//! Marketplace-listed release whose terms are on its listing. The per-row values are
//! backed by invariants asserted over whatever the catalog holds.
//!
//! The harness, the paged catalog walk and the member readers are the sibling suite
//! `published_catalog_text_and_links.rs`'s, reused rather than copied.

use std::collections::BTreeSet;

use crate::instance_lifecycle::Emulator;
use crate::published_catalog_text_and_links::{
    agreement_document_path, blueprint_catalog, image_of, text, LISTING_USAGE_TERMS_FRAGMENT,
    SERVICE_LICENSE_AGREEMENT_PREFIX,
};

/// Where AWS serves the agreement document of an image offered under a vendor's
/// product licence.
///
/// SOURCE: the `licenseUrl` values a recorded `GetBlueprints` answer reports for the
/// Windows Server releases and the current Amazon Linux release.
const VENDOR_LICENSE_AGREEMENT_PREFIX: &str = "https://d7umqicpi7263.cloudfront.net/eula/product/";

/// The agreement document served for an image AWS offers under its OWN terms, as
/// the `<product>/<agreement>.txt` path it is served at under
/// [`SERVICE_LICENSE_AGREEMENT_PREFIX`].
///
/// SOURCE: the `licenseUrl` a recorded `GetBlueprints` answer reports for the
/// application image published under a page of the AWS product site.
const SERVICE_AGREEMENT: &str = "lightsail/lightsail-eula.txt";

/// The copy published for an image that preinstalls an edition of the SQL Server
/// database engine on a Windows Server image, naming the `edition` the image
/// installs.
///
/// SOURCE: the paragraph a recorded `GetBlueprints` answer reports for the SQL
/// Server image — what the image is and who maintains it, what the blueprint lets a
/// caller run without installing the engine, and what running the engine on AWS is
/// worth — closing, as every recorded copy of a Marketplace-listed image does, by
/// naming the image on the Marketplace. Restated here rather than read off the
/// crate, so this suite pins the copy.
fn sql_server_copy(edition: &str) -> String {
    format!(
        "The SQL Server image is a supported and maintained Windows image provided by Amazon Web \
         Services (AWS) for use on Amazon Lightsail. With this blueprint you can run the instance \
         as a database server without needing to install SQL Server software. SQL Server on AWS \
         has lower TCO, higher performance, and the broadest and deepest capabilities. Learn more \
         about Microsoft SQL Server {edition} on the AWS Marketplace."
    )
}

/// The build date the Windows family and the application stacks rebuilt with it are
/// published at, which those rows report in `version`.
const IMAGE_BUILD_VERSION: &str = "2026.09.17";

/// Which form the agreement published for a row takes.
enum Licence {
    /// The `<product>/<agreement>.txt` document served under
    /// [`VENDOR_LICENSE_AGREEMENT_PREFIX`].
    VendorDocument(&'static str),
    /// The `<product>/<agreement>.txt` document served under
    /// [`SERVICE_LICENSE_AGREEMENT_PREFIX`].
    ServiceDocument(&'static str),
    /// The usage terms published on the image's own listing, which `licenseUrl`
    /// names as that listing with [`LISTING_USAGE_TERMS_FRAGMENT`].
    ListingUsageTerms,
}

/// One published image and the content the catalog publishes for it.
struct Row {
    /// The image.
    blueprint_id: &'static str,
    /// `Blueprint$name`, the friendly name published for the product.
    name: &'static str,
    /// Whether that name is one the id's words cannot produce, so the row proves
    /// the name is published rather than rendered.
    name_is_the_product_s: bool,
    /// `Blueprint$version`: the release of the software this image installs.
    version: &'static str,
    /// `Blueprint$licenseUrl`, as the form published for this image.
    licence: Licence,
}

/// SOURCE: the `name`, `version` and `licenseUrl` values a recorded `GetBlueprints`
/// answer reports for these rows, and the copy it reports for the SQL Server tier
/// and the application image offered under the service's own terms.
const ROWS: &[Row] = &[
    // An application image offered under the service's own terms: its name is the
    // product's own spelling, its version the release of the application, and its
    // agreement the document served for an image this service offers itself.
    Row {
        blueprint_id: "openclaw_ls_1_0",
        name: "OpenClaw",
        name_is_the_product_s: true,
        version: "2026.9.6",
        licence: Licence::ServiceDocument(SERVICE_AGREEMENT),
    },
    // Both editions of one product tier: one published copy, each row naming the
    // edition it installs, and the two licence forms the tier publishes.
    Row {
        blueprint_id: "windows_server_2022_sql_2022_express",
        name: "SQL Server 2022 Express",
        name_is_the_product_s: true,
        version: IMAGE_BUILD_VERSION,
        licence: Licence::ListingUsageTerms,
    },
    Row {
        blueprint_id: "windows_server_2022_sql_2019_express",
        name: "SQL Server 2019 Express",
        name_is_the_product_s: true,
        version: IMAGE_BUILD_VERSION,
        licence: Licence::VendorDocument(
            "5c071384-f68c-4519-9040-342072d7e3de/1402cd01-4590-4cf4-bd59-092f727456ca.txt",
        ),
    },
    // A Windows operating-system release: published by build date, with the
    // agreement document the releases it is published beside share.
    Row {
        blueprint_id: "windows_server_2025",
        name: "Windows Server 2025",
        name_is_the_product_s: false,
        version: IMAGE_BUILD_VERSION,
        licence: Licence::VendorDocument(
            "b0e459f5-2c38-4939-ad2a-d9784ecab690/0e7c7387-f24a-45b5-9206-e5ab5ff5fd9c.txt",
        ),
    },
    // An operating system published by its OWN release string, with an agreement
    // document of its own: an openly licensed system carries one too.
    Row {
        blueprint_id: "amazon_linux_2023",
        name: "Amazon Linux 2023",
        name_is_the_product_s: false,
        version: "2023.12.20260930.0",
        licence: Licence::VendorDocument(
            "f37c8255-1ff9-48bd-b5da-b5046f4fee68/17864b80-f5b6-4f0a-aa26-7346ef135ebc.txt",
        ),
    },
    // A Marketplace-listed release whose terms are published on its own listing,
    // and whose version is the distribution's release.
    Row {
        blueprint_id: "ubuntu_24_04",
        name: "Ubuntu 24 04",
        name_is_the_product_s: false,
        version: "24.04",
        licence: Licence::ListingUsageTerms,
    },
];

/// The friendly name an id's own words render: the derivation
/// `Instance$blueprintName` documents, which a published product name is NOT bound
/// to.
fn name_from_id(blueprint_id: &str) -> String {
    blueprint_id
        .split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// RULE: each row reports the name, the release and the agreement published for
/// THAT image, in the form AWS publishes each of them.
#[tokio::test]
async fn a_published_image_reports_the_name_release_and_agreement_published_for_it() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;

    for row in ROWS {
        let case = row.blueprint_id;
        let reported = image_of(&catalog, case);

        assert_eq!(
            text(&reported, "name"),
            row.name,
            "case {case}: expected the friendly name published for this image, {:?}, got \
             {reported:?}",
            row.name
        );
        if row.name_is_the_product_s {
            assert_ne!(
                text(&reported, "name"),
                name_from_id(case),
                "case {case}: the published name is the product's own, not the id's words, got \
                 {reported:?}"
            );
        }
        assert_eq!(
            text(&reported, "version"),
            row.version,
            "case {case}: expected the release of the software this image installs, {:?}, got \
             {reported:?}",
            row.version
        );

        let product_url = text(&reported, "productUrl");
        let expected_licence = match row.licence {
            Licence::VendorDocument(agreement) => {
                format!("{VENDOR_LICENSE_AGREEMENT_PREFIX}{agreement}")
            }
            Licence::ServiceDocument(agreement) => {
                format!("{SERVICE_LICENSE_AGREEMENT_PREFIX}{agreement}")
            }
            Licence::ListingUsageTerms => format!("{product_url}{LISTING_USAGE_TERMS_FRAGMENT}"),
        };
        assert_eq!(
            text(&reported, "licenseUrl"),
            expected_licence,
            "case {case}: expected the agreement published for THIS image, {expected_licence:?}, \
             got {reported:?}"
        );
    }
}

/// RULE: the copy a row reports is the copy published for that image — the tier's
/// own paragraph where one paragraph is published for the tier, each row naming the
/// image it is reported for.
#[tokio::test]
async fn a_published_image_reports_the_catalog_copy_published_for_it() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;

    // The product tier published with ONE paragraph: each edition reports it,
    // naming its own edition, so neither row carries the other's copy.
    for (blueprint_id, edition) in [
        ("windows_server_2022_sql_2022_express", "2022 Express"),
        ("windows_server_2022_sql_2019_express", "2019 Express"),
    ] {
        let description = text(&image_of(&catalog, blueprint_id), "description");
        assert_eq!(
            description,
            sql_server_copy(edition),
            "case {blueprint_id}: expected the copy published for this image, got {description:?}"
        );
    }

    // The application image offered under the service's own terms: its copy is the
    // one published for the application, naming what it is and what it integrates
    // with.
    let description = text(&image_of(&catalog, "openclaw_ls_1_0"), "description");
    assert_eq!(
        description,
        "OpenClaw is an open-source autonomous AI agent (formerly Clawdbot/Moltbot). It runs \
         continuously in the background on your own server, connecting to messaging platforms \
         like Slack, Telegram, WhatsApp, and Discord as its primary interface. OpenClaw features \
         proactive task execution, multi-channel integration, and the ability to run code, manage \
         files, and browse the web.",
        "case openclaw_ls_1_0: expected the copy published for this image, got {description:?}"
    );
}

/// RULE, over whatever the catalog holds: a licence link is either the image's own
/// listing (whole or at its usage section) or a `<product>/<agreement>.txt` document
/// on one of AWS's licence hosts — and the catalog reports documents on BOTH hosts,
/// so the host is published with the document rather than one host standing for the
/// whole catalog. The releases and the copies are the rows' own.
#[tokio::test]
async fn every_published_image_carries_its_own_release_copy_and_agreement_host() {
    let emulator = Emulator::new();
    let catalog = blueprint_catalog(&emulator).await;
    assert!(
        catalog.len() > 20,
        "case the whole catalog: expected the published images, got {} rows",
        catalog.len()
    );

    let mut hosts: BTreeSet<&str> = BTreeSet::new();
    let mut versions: BTreeSet<String> = BTreeSet::new();
    let mut copies: BTreeSet<String> = BTreeSet::new();

    for blueprint in &catalog {
        let case = text(blueprint, "blueprintId");

        let version = text(blueprint, "version");
        assert!(
            !version.is_empty(),
            "case {case}: expected the release of the software this image installs, got \
             {blueprint:?}"
        );
        versions.insert(version);

        let description = text(blueprint, "description");
        assert!(
            copies.insert(description.clone()),
            "case {case}: a copy is published for the image, so two rows share one only where one \
             paragraph names both, got {description:?}"
        );

        let Some(license_url) = blueprint["licenseUrl"].as_str() else {
            continue;
        };
        if let Some(path) = agreement_document_path(license_url) {
            let parts: Vec<&str> = path.split('/').collect();
            assert!(
                parts.len() == 2 && !parts[0].is_empty() && parts[1].ends_with(".txt"),
                "case {case}: expected a <product>/<agreement>.txt document, got {license_url:?}"
            );
            for host in [
                VENDOR_LICENSE_AGREEMENT_PREFIX,
                SERVICE_LICENSE_AGREEMENT_PREFIX,
            ] {
                if license_url.starts_with(host) {
                    hosts.insert(host);
                }
            }
            continue;
        }
        let page = text(blueprint, "productUrl");
        assert!(
            license_url == page || license_url == format!("{page}{LISTING_USAGE_TERMS_FRAGMENT}"),
            "case {case}: expected this image's own listing, whole or at its usage section, or an \
             agreement document on an AWS licence host, got {license_url:?}"
        );
    }

    assert_eq!(
        hosts.len(),
        2,
        "case the whole catalog: expected an agreement document on each licence host AWS publishes \
         one at, got {hosts:?}"
    );
    assert!(
        versions.len() > 5,
        "case the whole catalog: a version is the release THIS image installs, so the catalog \
         reports many, got {versions:?}"
    );
}
