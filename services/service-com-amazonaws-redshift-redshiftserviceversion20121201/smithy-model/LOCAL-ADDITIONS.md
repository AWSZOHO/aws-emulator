# Local additions to the Smithy model snapshot

`com-amazonaws-redshift-redshiftserviceversion20121201.json` in this directory is
a snapshot of the published Amazon Redshift model and is kept EXACTLY as shipped:
it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of the
crate's source and lost on the next refresh.

AWS answers some operations with members that snapshot does not declare. Each is
declared in this crate's own source instead, from the small overlay model
`local-additions.json` beside the snapshot, so the declaration is generated the
same way every modelled shape is — one member list, one set of traits, no
hand-written schema or serializer. The same mechanism is used by
`services/service-com-amazonaws-wisdom-wisdomservice`
(`smithy-model/local-additions.json` +
`src/ops/types/quick_response_data_types.rs`) and by
`services/service-com-amazonaws-workspaces-workspacesservice`.

## `Cluster$AvailabilityZoneRelocation`, `Cluster$AzDisasterRecoveryStatus` and `Cluster$IsMaintenanceWindowActivated`

- **What AWS does**: every answer that carries a `Cluster` — `CreateCluster`,
  every `Modify*`, `RestoreFromClusterSnapshot`, `DescribeClusters` — reports
  these three beside the members the snapshot declares. Recorded in the
  `simparity-wire-aws-v1` wire fixtures `redshift-aqua-configuration-modify-transition`
  (step `task#3`) and `redshift-create-cluster-lifecycle` (steps `task#1`,
  `task#2`), where a cluster created with Availability Zone relocation enabled,
  and with no maintenance deferral on it, reports `enabled`, `enabled` and
  `true`.
  - `AvailabilityZoneRelocation` is the relocation OPTION's enablement, which the
    snapshot's `AvailabilityZoneRelocationStatus` reports as well: one value, two
    elements.
  - `AzDisasterRecoveryStatus` is the enablement of the cluster's
    Availability-Zone-level recovery. Relocating a provisioned cluster into
    another zone is that recovery — "the option to enable relocation for an
    Amazon Redshift cluster between Availability Zones after the cluster is
    created" (`smithy_query(query="doc", shape="CreateClusterMessage",
    member="AvailabilityZoneRelocation")`) — so it carries the same enablement.
  - `IsMaintenanceWindowActivated` is whether the cluster's preferred maintenance
    window is in force. A cluster has one from the moment it is created ("if you
    do not specify a maintenance window, Amazon Redshift assigns a 30-minute
    maintenance window"), and the one thing that suspends it is a deferral, which
    `ModifyClusterMaintenance` sets and clears.
- **What the snapshot declares**: `com.amazonaws.redshift#Cluster` with
  sixty-five members, none of them these three. It declares nothing of any of
  those names anywhere.
- **Where they are declared**: `src/ops/types/cluster_types.rs`, whose `Cluster`
  is the single type every cluster write and read reports. It is generated from
  `local-additions.json`, which restates the sixty-five modelled members — with
  their own targets, so every scalar's type and every list's item element name are
  captured exactly as the snapshot spells them — and adds the three. The module is
  DECLARED from `src/ops/types_local/mod.rs` (reached as
  `crate::service::types_local`), not from the `@generated` `types/mod.rs`, which
  a model update rewrites with only the modules the generator rendered; the
  generated `shared_types.rs` re-exports the type, so every module rendered
  against the snapshot resolves `Cluster` through `types/mod.rs` as before.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads. The structures (`Endpoint`,
  `PendingModifiedValues`, `AquaConfiguration` and the rest) are resolved through
  the Rust field's type rather than through the model, so the overlay declares the
  shape without restating its members; the modelled types in `shared_types.rs` are
  what those members read and write. The lists restate their item target and its
  `@xmlName`, which is what the awsQuery writer reads off them.
- **Where the values come from**: `crate::state::populate_derived_members`, the
  one rule every path that writes a cluster record runs, so the create, modify,
  restore and read paths cannot report different values for one cluster.

`tests/all/cluster_relocation_and_maintenance_members.rs` pins the three members
on the wire, over a table of relocation options and of deferral forms, and its
last test pins this overlay against the snapshot: every restated shape is compared
declaration for declaration, and `Cluster` must differ from the snapshot's by
exactly those three members. If the snapshot is ever refreshed with them, with a
member the overlay does not restate, or with a changed target or list item name,
that test fails — and the local declaration should then give way to the modelled
shape.

## `ClusterDbRevision$CurrentDatabasePatchRevision`

- **What AWS does**: `DescribeClusterDbRevisions` reports a
  `CurrentDatabasePatchRevision` element beside the `CurrentDatabaseRevision` the
  snapshot declares, carrying the patch revision of the engine build the cluster
  is on. Recorded in the `simparity-wire-aws-v1` wire fixture
  `redshift-cluster-iam-roles-and-snapshots` (step `task#12`), where the revision
  read of a provisioned cluster carries both elements.
- **What the snapshot declares**: `com.amazonaws.redshift#ClusterDbRevision` with
  four members — `ClusterIdentifier`, `CurrentDatabaseRevision`,
  `DatabaseRevisionReleaseDate` and `RevisionTargets` — and nothing of that name
  anywhere.
- **Where it is declared**: `src/ops/types/cluster_db_revision_types.rs`, whose
  `ClusterDbRevision` is the single type of this crate that a database-revision
  read answers with, generated from `local-additions.json` the same way
  `Cluster` is and declared from `src/ops/types_local/mod.rs`; the generated
  `describe_cluster_db_revisions_types.rs` re-exports it, so every module
  rendered against the snapshot resolves the shape as before.
- **Where the value comes from**: `crate::state::cluster_db_revision`, which
  reads it off the cluster's own stored engine version through
  `crate::state::engine_patch_revision` — the patch component of the engine build
  that version is published with, so what this reports and what a cluster version
  read reports cannot disagree.

`tests/all/cluster_db_revision_patch_revision.rs` pins the member on the wire and
pins this overlay against the snapshot the same way.

## `LoggingStatus$DeprecatedBucketPolicy`

- **What AWS does**: every answer that carries a `LoggingStatus` —
  `EnableLogging`, `DisableLogging`, `DescribeLoggingStatus` — reports a
  `DeprecatedBucketPolicy` boolean beside the members the snapshot declares,
  whether or not logging is on. Recorded in the `simparity-wire-aws-v1` wire
  fixture `redshift-cluster-audit-logging-and-catalog-registration` (steps
  `task#3`, `task#4`, `task#8` and `task#9`), where a cluster logging to an S3
  bucket whose policy is the superseded form reports `true` and a cluster logging
  to Amazon CloudWatch Logs reports `false`.
  - It is whether the bucket policy admitting the delivery is the form the Amazon
    Redshift Cluster Management Guide supersedes — the one granting to the
    log-delivery IAM user of the service's own account rather than to the
    log-delivery service principal — which is what a client reads to decide
    whether it has to migrate a bucket policy.
- **What the snapshot declares**: `com.amazonaws.redshift#LoggingStatus` with nine
  members, none of them this one. It declares nothing of that name anywhere.
- **Where it is declared**: `src/ops/types/logging_status_types.rs`, whose three
  types are the ones this crate answers a logging status with
  (`EnableLoggingOutput`, `DisableLoggingOutput`,
  `DescribeLoggingStatusOutput`) — one modelled shape projected once per
  operation, as the generated rendering projects it. It is generated from
  `local-additions.json` the same way `Cluster` is and declared from
  `src/ops/types_local/mod.rs`; the generated `enable_logging_types.rs`,
  `disable_logging_types.rs` and `shared_types.rs` re-export each type and its
  schema, so every module rendered against the snapshot resolves them as before.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads — `S3KeyPrefixValue` and `LogDestinationType`
  with their own traits and values, `LogTypeList` with its item target, and
  `S3TablePublishStatus` as a structure whose members are resolved through the
  Rust field's type.
- **Where the value comes from**: `crate::state::ClusterLogging`, the one record
  every path that reports a logging status builds its answer from, which holds the
  policy form Amazon S3's own answer established when the delivery was configured
  (`crate::state::resolve_log_bucket`).

`tests/all/logging_status_reported_members.rs` pins the member on the wire, over a
table of bucket-policy forms and destinations, and pins this overlay against the
snapshot the same way.

## `DataShare$DataShareId`, `DataShare$ProducerNamespaceArn` and `DataShare$DataShareInternalType`

- **What AWS does**: every answer that carries a `DataShare` —
  `DescribeDataShares`, `DescribeDataSharesForProducer`,
  `DescribeDataSharesForConsumer` and the five datashare writes — reports these
  three beside the members the snapshot declares. Recorded in the
  `simparity-wire-aws-v1` wire fixture
  `redshift-cluster-audit-logging-and-catalog-registration` (step `task#12`),
  where the producer read of a namespace registered with the Glue Data Catalog
  reports the identifier the service assigned the share, the ARN of the producing
  namespace, and the internal kind of share the registration created.
  - `DataShareId` is the identifier the service assigns the share itself, which a
    consumer flow passes on; it is reported for every datashare the service
    holds.
  - `ProducerNamespaceArn` is the ARN of the namespace that produces the share —
    `arn:aws:redshift:<region>:<account>:namespace:<namespace>` — reported beside
    the `ProducerArn` the snapshot declares.
  - `DataShareInternalType` is the internal kind of a share the SERVICE created
    rather than a database `CREATE DATASHARE`, so only a share the service minted
    carries one.
- **What the snapshot declares**: `com.amazonaws.redshift#DataShare` with six
  members — `DataShareArn`, `ProducerArn`, `AllowPubliclyAccessibleConsumers`,
  `DataShareAssociations`, `ManagedBy` and `DataShareType` — and nothing of any
  of those three names anywhere.
- **Where they are declared**: `src/ops/types/data_share_projections.rs`, whose
  five structures are the projections of that one shape this crate answers a
  datashare with — the record it stores and the three reads list, and one per
  datashare write. They are generated from `local-additions.json` the same way
  `Cluster` is and declared from `src/ops/types_local/mod.rs`; the generated
  `shared_types.rs`, `authorize_data_share_types.rs`,
  `deauthorize_data_share_types.rs`,
  `disassociate_data_share_consumer_types.rs` and `reject_data_share_types.rs`
  re-export each type and its schema, so every module rendered against the
  snapshot resolves them as before.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads — `DataShareType` with its value,
  `DataShareAssociationList` with its item target, and `DataShareAssociation` as
  a structure whose members are resolved through the Rust field's type.
- **Where the values come from**: `crate::state::open_namespace_data_share`, the
  one path of this control plane that creates a datashare, which assigns the
  identifier and records the producing namespace and the internal kind on the
  stored record — so every read and write of that share reports the same three.

`tests/all/data_share_published_members.rs` pins the members on the wire, over a
table of namespaces, consumers and the operations that answer a datashare, and
pins this overlay against the snapshot the same way.

## `ScheduledActionTypeValues`' wider value set

- **What AWS does**: `DescribeScheduledActions` admits seven values at
  `TargetActionType` — a request naming one AWS accepts but the snapshot does not
  declare is SERVED, narrowing the list to the actions of that type, which is an
  empty page when the account holds none. A request naming a value outside the
  type is refused with the constraint clause `Member must satisfy enum value set:
  [PauseCluster, RestoreFromClusterSnapshot, ResizeCluster, ResumeCluster,
  DeleteCluster, ModifyClusterParameterGroup, CreateCluster]` — the service's own
  statement of the values that type admits.
- **What the snapshot declares**:
  `com.amazonaws.redshift#ScheduledActionTypeValues` with `ResizeCluster`,
  `PauseCluster` and `ResumeCluster` only — one value per member of
  `ScheduledActionType`, the union a scheduled action's own target action is — so
  a read filtered by any of the other four would be refused as a value outside the
  type, and the refusal of any other value would state a set short of what the
  service admits.
- **Where it is declared**: `src/ops/types/describe_scheduled_actions_types.rs`,
  whose `DescribeScheduledActionsInput` is the one type this request is read into
  and the schema the boundary walk validates it against. It names
  `local-additions.json` as the model it is generated from, which restates the
  eight modelled members — with their own targets, so every scalar's type and the
  filter list's item element name are captured exactly as the snapshot spells them
  — and declares the type with the four values beside the snapshot's three. The
  value catalogue the input is validated against is
  `ADMITTED_SCHEDULED_ACTION_TYPES`, beside the declaration.
- **What else is in the overlay**: only the shapes those members target, and only
  as much of each as codegen reads — `BooleanOptional` and `IntegerOptional` as
  the scalars they are, `ScheduledActionFilterList` with its item target and
  `@xmlName`, and `ScheduledActionFilter` as a structure whose members are
  resolved through the Rust field's type. `ScheduledActionType`, the union a
  scheduled action's target action is, is a different shape and stays declared
  from the snapshot: it carries one member per operation the SCHEDULER runs, which
  is the three, not the seven a read may filter by.
- **Where the ORDER comes from**: `src/service/stated_enum_value_sets.rs`, where
  every value-set order of this service lives. The order a refusal lists a set in
  is not a property of the model, so it is not in the overlay.

`tests/all/published_enum_value_sets.rs` pins both halves: every admitted value on
the wire, served and narrowing the list rather than refused; the order the refusal
of a value outside the type lists the whole set in; and this overlay against the
snapshot, where every value the snapshot declares must stay admitted and exactly
four may be added. If the snapshot is ever refreshed with them, that suite fails —
and the local declaration should then give way to the modelled shape.
