// SPDX-License-Identifier: CC0-1.0

//! The asset TYPES of a domain: the named, revisioned schemas an asset is created against.
//!
//! An asset type is a name, the project that owns it, and every revision created under that
//! name. The model gives `CreateAssetType` no companion `UpdateAssetType` and makes
//! `revision` a REQUIRED output of both `CreateAssetType` and `GetAssetType` (smithy_query
//! operation="CreateAssetType,GetAssetType"), so re-creating a name is the only way a second
//! revision can come about — exactly as it is for a metadata form type
//! ([`super::FormType`]), whose store this one mirrors.
//!
//! Everything here is re-exported from the store's root, so a handler reaches it as
//! `crate::state::…` like the rest of the store.

use super::*;

/// One stored DataZone asset type: a name, the project that owns it, and every revision
/// created under that name.
///
/// A revision carries what a create of that name supplied (its description and its metadata
/// forms); the name, the domain and the owning project identify the type itself and so are
/// held once, beside the history.
#[derive(Debug, Clone)]
pub struct AssetType {
    pub name: String,
    pub domain_id: String,
    pub owning_project_id: String,
    /// Where the type was ORIGINALLY created, when that is not this domain: `None` for a type
    /// a create in this domain minted, and Amazon DataZone's own catalog
    /// ([`MANAGED_CATALOG_DOMAIN_ID`], [`MANAGED_CATALOG_PROJECT_ID`]) for one the SERVICE
    /// defines, which is published there and only registered here.
    pub origin_domain_id: Option<String>,
    pub origin_project_id: Option<String>,
    /// Every revision, keyed by its number so the greatest key is the latest. Bounded by
    /// [`MAX_ASSET_TYPE_REVISIONS`].
    pub revisions: BTreeMap<u32, AssetTypeRevision>,
}

impl AssetType {
    /// Whether this record is one of the asset types the SERVICE defines, rather than one a
    /// caller created: decided by the catalog ([`managed_asset_type`]), which is the one
    /// place that says which names the service owns — the same rule
    /// [`FormType::is_service_defined`] states for a metadata form type.
    #[must_use]
    pub fn is_service_defined(&self) -> bool {
        managed_asset_type(&self.name).is_some()
    }

    /// The greatest revision number stored, i.e. the one a `GetAssetType` that names no
    /// `revision` reports and the one an asset created against this type is bound to.
    pub fn latest_revision(&self) -> Option<&AssetTypeRevision> {
        self.revisions.values().next_back()
    }

    /// The EARLIEST revision stored: the one that brought the type into being, which is what
    /// `createdAt`/`createdBy` report for it.
    pub fn first_revision(&self) -> Option<&AssetTypeRevision> {
        self.revisions.values().next()
    }

    /// The revision addressed by a `revision` string, by the rule [`revision_number`]
    /// states. `None` when this asset type has no such revision.
    pub fn revision(&self, revision: &str) -> Option<&AssetTypeRevision> {
        self.revisions.get(&revision_number(revision)?)
    }

    /// The number the NEXT create under this name records. Revision numbers never go
    /// backwards, even once an earlier revision is gone: the next one is one past the
    /// greatest ever stored under this name.
    pub fn next_revision_number(&self) -> u32 {
        self.revisions.keys().next_back().copied().unwrap_or(0) + 1
    }

    /// Every metadata form any revision of this type declares.
    ///
    /// EVERY recorded revision counts: a revision is a record this store still serves
    /// (`GetAssetType` reads one by number), so a form type one of them binds is still
    /// referenced even when the newest revision dropped the form — the same rule an asset's
    /// revisions follow ([`Domain::form_type_blocker`]).
    pub fn forms_of_every_revision(&self) -> impl Iterator<Item = &AssetTypeForm> {
        self.revisions
            .values()
            .flat_map(|revision| revision.forms.values())
    }
}

/// One revision of a stored asset type: what the create that recorded it supplied.
#[derive(Debug, Clone)]
pub struct AssetTypeRevision {
    /// The revision number, rendered as the modelled `Revision` string: the first one
    /// minted under a name renders as [`FIRST_REVISION`].
    pub revision: u32,
    pub description: Option<String>,
    /// The metadata forms attached to the type, keyed by form name. A `BTreeMap` so the
    /// forms are reported in one stable order whatever order the request listed them in;
    /// the modelled `FormsOutputMap` is bounded at 10 entries, which the request-level
    /// constraint on `formsInput` already enforces.
    pub forms: BTreeMap<String, AssetTypeForm>,
    pub created_at_ms: i64,
    /// The DataZone user whose create recorded this revision.
    pub created_by: String,
}

impl AssetTypeRevision {
    /// This revision as the modelled `Revision` string.
    pub fn revision_string(&self) -> String {
        self.revision.to_string()
    }
}

/// The most revisions this emulator keeps for one asset type. Re-creating a name appends a
/// revision, so this is the bound on that caller-driven growth; the refusal past it is
/// `CreateAssetType`'s `ServiceQuotaExceededException`, the same trade
/// [`MAX_FORM_TYPE_REVISIONS`] makes for a metadata form type.
pub const MAX_ASSET_TYPE_REVISIONS: usize = 100;

/// One metadata form attached to an asset type: the stored form of the modelled
/// `FormEntryOutput` (`typeName`, `typeRevision`, `required`).
#[derive(Debug, Clone)]
pub struct AssetTypeForm {
    pub type_name: String,
    pub type_revision: String,
    pub required: Option<bool>,
}

/// The form type whose form EVERY asset type carries: the common details of an asset, one
/// of the form types the service defines ([`MANAGED_FORM_TYPES`]), so it is registered in
/// every domain and a form of it resolves without any `CreateFormType`.
pub const ASSET_COMMON_DETAILS_FORM_TYPE_NAME: &str = "amazon.datazone.AssetCommonDetailsFormType";

/// The `formName` that form is reported under.
///
/// The naming convention the service's own forms follow: the type's name with the service
/// namespace and the `Type` suffix dropped, which is also how the form of a job run node is
/// named after its type ([`JOB_RUN_FORM_NAME`] for `amazon.datazone.JobRunFormType`).
/// Unqualified, as `FormName`'s own pattern requires (smithy_query shape="FormName").
pub const ASSET_COMMON_DETAILS_FORM_NAME: &str = "AssetCommonDetailsForm";

/// The most forms a type REPORTS: the modelled `FormsOutputMap` is bounded at 10 entries
/// (smithy_query shape="FormsOutputMap"), which is also the bound on the `formsInput` a
/// create may name, so a type whose create filled the map has no room left for the form the
/// service attaches.
pub const MAX_TYPE_FORMS: usize = 10;

/// The forms one revision of the asset type `type_name` REPORTS: the ones the create that
/// recorded it named, plus the common details form the service attaches to every asset type
/// a caller creates.
///
/// Recorded behaviour: an asset type created with forms of its own is reported carrying
/// those forms and the common details form beside them — the service defines that form for
/// every asset, so every type a CALLER creates declares it and no create has to. A create
/// that named a form of that type itself already supplies it, under the name it chose, so
/// the type carries one such form either way rather than two; and a create that filled the
/// modelled map leaves no entry for it ([`MAX_TYPE_FORMS`]). An asset type the SERVICE
/// defines declares exactly the forms its own catalog entry publishes
/// ([`managed_asset_types`]), so nothing is attached to it here.
///
/// The one projection every reader of an asset type uses (`CreateAssetType`, `GetAssetType`,
/// `SearchTypes`), so they cannot report one stored revision's forms differently.
#[must_use]
pub fn asset_type_forms_output(
    type_name: &str,
    revision: &AssetTypeRevision,
) -> std::collections::HashMap<String, crate::ops::types::FormEntryOutput> {
    let mut forms: std::collections::HashMap<String, crate::ops::types::FormEntryOutput> = revision
        .forms
        .iter()
        .map(|(form_name, form)| {
            (
                form_name.clone(),
                crate::ops::types::FormEntryOutput {
                    type_name: form.type_name.clone(),
                    type_revision: form.type_revision.clone(),
                    required: form.required,
                },
            )
        })
        .collect();
    let already_declared = managed_asset_type(type_name).is_some()
        || revision
            .forms
            .values()
            .any(|form| form.type_name == ASSET_COMMON_DETAILS_FORM_TYPE_NAME);
    if !already_declared && forms.len() < MAX_TYPE_FORMS {
        forms.insert(
            ASSET_COMMON_DETAILS_FORM_NAME.to_string(),
            crate::ops::types::FormEntryOutput {
                type_name: ASSET_COMMON_DETAILS_FORM_TYPE_NAME.to_string(),
                // The service defines the type once, so the form is of its first revision,
                // which is the revision every domain registers it at
                // ([`managed_form_types`]).
                type_revision: FIRST_REVISION.to_string(),
                // The service DECLARES the form it attaches, so the type reports what it
                // declared: the common details of an asset are not required of one.
                // Recorded behaviour — the entry carries the member with that value rather
                // than leaving it absent.
                required: Some(false),
            },
        );
    }
    forms
}

/// The asset-type revision an asset (or a new revision of one) is bound to, or the
/// message a `typeRevision` that names no revision of that type is refused with.
///
/// "--type-revision (if used) must match a valid revision of the asset type"
/// (smithy_query query="doc" shape="CreateAsset"): a pinned revision is checked against the
/// revisions the STORED type HAS — every revision the type's history holds is a valid one,
/// not just the current — and a type no store holds — one the SERVICE defines, such as
/// `amazon.datazone.RelationalTable` — carries no revision to check against, so a pin on it
/// is taken as given. A request that pins none keeps `fallback` (the revision the asset is
/// already bound to, for a new revision of an existing asset), else takes the revision the
/// stored type is CURRENTLY at, else the first revision.
///
/// Shared by `CreateAsset` and `CreateAssetRevision` so the two cannot read one
/// `typeRevision` differently.
pub fn asset_type_revision(
    domain: &Domain,
    type_identifier: &str,
    pinned: Option<&str>,
    fallback: Option<&str>,
) -> Result<String, String> {
    let stored = domain.asset_types.get(type_identifier);
    let current = stored
        .and_then(AssetType::latest_revision)
        .map(AssetTypeRevision::revision_string);
    if let (Some(pinned), Some(stored)) = (pinned, stored) {
        if stored.revision(pinned).is_none() {
            return Err(format!(
                "typeRevision {pinned} is not a revision of asset type {type_identifier}, which is at revision {}",
                current.clone().unwrap_or_else(|| FIRST_REVISION.to_string())
            ));
        }
    }
    Ok(pinned
        .map(str::to_string)
        .or_else(|| fallback.map(str::to_string))
        .or(current)
        .unwrap_or_else(|| FIRST_REVISION.to_string()))
}

/// The `ResourceNotFoundException` message DataZone answers for an asset type it cannot
/// find — [`ResourceKind::AssetType`]'s not-found text, recorded from the service and
/// worded the way a missing form type's and a missing asset's are
/// ([`FORM_TYPE_NOT_FOUND_MESSAGE`]): the resource is named by its API type name, and
/// nothing the caller sent appears in it. Every handler that addresses an asset type
/// (`GetAssetType`, `DeleteAssetType`) answers this one text, so they cannot drift.
pub const ASSET_TYPE_NOT_FOUND_MESSAGE: &str =
    "The given AssetType doesn't exist. Try creating AssetType before accessing it.";
