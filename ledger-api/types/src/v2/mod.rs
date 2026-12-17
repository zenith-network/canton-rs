mod acs;
mod admin;
mod commands;
mod completion;
mod empty;
mod event_format;
mod events;
mod filters;
mod offset_checkpoint;
mod pagination;
mod reassignment;
mod template;
mod topology_events;
mod topology_format;
mod topology_transaction;
mod transaction;
mod transaction_format;
mod transaction_shape;
mod update;
mod update_format;
mod version;

pub use acs::{ActiveContract, ContractEntry, IncompleteAssigned, IncompleteUnassigned};
pub use admin::{PartyDetails, Right, Rights, User, rights};
pub use commands::{
    Command, Commands, Create, CreateAndExercise, CreateAndExerciseCommand, CreateCommand,
    Exercise, ExerciseByKey, ExerciseByKeyCommand, ExerciseCommand,
};
pub use completion::Completion;
pub use empty::Empty;
pub use event_format::EventFormat;
pub use events::{
    AcsDeltaEvent, Archived, ArchivedEvent, CastError, Created, CreatedEvent, CreatedWithKey,
    Event, Exercised, ExercisedEvent, LedgerEffectEvent,
};
pub use filters::{CumulativeFilter, Filters, InterfaceFilter, TemplateFilter, WildcardFilter};
pub use offset_checkpoint::{OffsetCheckpoint, SynchronizerTime};
pub use pagination::{Page, PageBytesToken, PageStringToken};
pub use reassignment::{AssignedEvent, Reassignment, ReassignmentEvent, UnassignedEvent};
pub use template::{
    ChoiceByKeyValue, ChoiceValue, Implements, Interface, TemplateOrInterface, TemplateValue,
    TemplateValueWithKey,
};
pub use topology_events::{
    ParticipantAuthorizationAdded, ParticipantAuthorizationChanged,
    ParticipantAuthorizationOnboarding, ParticipantAuthorizationRevoked, ParticipantPermission,
    TopologyEvent,
};
pub use topology_format::{ParticipantAuthorizationTopologyFormat, TopologyFormat};
pub use topology_transaction::TopologyTransaction;
pub use transaction::Transaction;
pub use transaction_format::TransactionFormat;
pub use transaction_shape::{AcsDelta, LedgerEffects, TransactionShape, TxShape};
pub use update::Update;
pub use update_format::UpdateFormat;
pub use version::{
    ExperimentalFeatures, FeaturesDescriptor, OffsetCheckpointFeature, PackageFeature,
    PartyManagementFeature, UserManagementFeature,
};

/// Value of this type has a Ledger offset associated with it.
///
/// Typically this is some sort of Ledger update or event.
pub trait HasOffset {
    /// Get ledger offset
    fn offset(&self) -> i64;
}
