use std::ops::{Deref, DerefMut};

use canton_types::{LedgerString, PartyId, UserId};
use ledger_api_proto::com::daml::ledger::api::v2::admin as proto;
use ledger_api_value::v2::errors::{IntoValueError as _, ValueError};
use protobuf_utils::{InvalidProtoField as _, RequiredProtoField as _};

/// Party details
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PartyDetails {
    /// The stable unique identifier of a Daml party.
    pub party: PartyId,

    /// `true` if party is hosted by the participant and the party shares the same identity provider
    /// as the user issuing the request.
    pub is_local: bool,

    /// Identity provider ID
    ///
    /// If set to `None`, there could be 3 options:
    ///
    /// 1. the party is managed by the default identity provider.
    /// 2. party is not hosted by the participant.
    /// 3. party is hosted by the participant, but is outside of the user's identity provider.
    pub identity_provider_id: Option<LedgerString>,
    // TODO: implement missing local_metadata field
}

impl From<PartyDetails> for proto::PartyDetails {
    fn from(value: PartyDetails) -> Self {
        Self {
            party: value.party.into(),
            is_local: value.is_local,
            local_metadata: None, // TODO: add conversion when the field is implemented
            identity_provider_id: value
                .identity_provider_id
                .map(Into::into)
                .unwrap_or_default(),
        }
    }
}

impl TryFrom<proto::PartyDetails> for PartyDetails {
    type Error = ValueError;

    fn try_from(value: proto::PartyDetails) -> Result<Self, Self::Error> {
        let party = PartyId::new(value.party)
            .validated_of::<proto::PartyDetails>("party")
            .no_msg()?;
        let identity_provider_id = (!value.identity_provider_id.is_empty())
            .then(|| {
                LedgerString::new(value.identity_provider_id)
                    .validated_of::<proto::PartyDetails>("identity_provider_id")
                    .no_msg()
            })
            .transpose()?;

        Ok(Self {
            party,
            is_local: value.is_local,
            identity_provider_id,
        })
    }
}

/// Users are used to dynamically manage the rights given to Daml applications. They are stored and
/// managed per participant node.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct User {
    /// The user identifier.
    pub id: UserId,

    /// The primary party as which this user reads and acts by default on the ledger *provided* it
    /// has the corresponding `CanReadAs(primary_party)` or `CanActAs(primary_party)` rights.
    ///
    /// Ledger API clients SHOULD set this field to a non-empty value for all users to enable the
    /// users to act on the ledger using their own Daml party. Users for participant administrators
    /// MAY have an associated primary party.
    ///
    /// Modifiable
    pub primary_party: Option<PartyId>,

    /// When set to `true`, then the user is denied all access to the Ledger API. Otherwise, the
    /// user has access to the Ledger API as per the user's rights.
    ///
    /// Modifiable
    pub is_deactivated: bool,

    /// The ID of the identity provider configured by "Identity Provider Config". If not set, assume
    /// the user is managed by the default identity provider.
    pub identity_provider_id: Option<LedgerString>,

    /// If set to `true`, the user may authenticate against the Ledger API by signing a Party JWT
    /// using the primary party's signing key.
    ///
    /// Modifiable
    pub primary_party_authentication: bool,
    // TODO: implement missing fields:
    // - metadata
}

impl User {
    /// Create new user
    pub fn new(id: UserId) -> Self {
        Self {
            id,
            primary_party: None,
            is_deactivated: false,
            identity_provider_id: None,
            primary_party_authentication: false,
        }
    }

    /// Create new user with primary party
    pub fn new_with_primary_party(id: UserId, primary_party: PartyId) -> Self {
        Self {
            id,
            primary_party: Some(primary_party),
            is_deactivated: false,
            identity_provider_id: None,
            primary_party_authentication: false,
        }
    }

    /// Set `is_deactivated` flag to `true`
    pub fn deactivated(mut self) -> Self {
        self.is_deactivated = true;
        self
    }

    /// Set `primary_party_authentication` flag to `true`
    pub fn with_primary_party_authentication(mut self) -> Self {
        self.primary_party_authentication = true;
        self
    }

    /// Set identity provider ID
    pub fn with_identity_provider_id(mut self, identity_provider_id: LedgerString) -> Self {
        self.identity_provider_id = Some(identity_provider_id);
        self
    }
}

impl From<User> for proto::User {
    fn from(value: User) -> Self {
        Self {
            id: value.id.into(),
            primary_party: value.primary_party.map(Into::into).unwrap_or_default(),
            is_deactivated: value.is_deactivated,
            metadata: None,
            identity_provider_id: value
                .identity_provider_id
                .map(Into::into)
                .unwrap_or_default(),
            primary_party_authentication: value.primary_party_authentication,
        }
    }
}

impl TryFrom<proto::User> for User {
    type Error = ValueError;

    fn try_from(value: proto::User) -> Result<Self, Self::Error> {
        type Proto = proto::User;

        let id = UserId::new(value.id).validated_of::<Proto>("id").no_msg()?;
        let primary_party = (!value.primary_party.is_empty())
            .then(|| {
                PartyId::new(value.primary_party)
                    .validated_of::<Proto>("primary_party")
                    .no_msg()
            })
            .transpose()?;
        let identity_provider_id = (!value.identity_provider_id.is_empty())
            .then(|| {
                LedgerString::new(value.identity_provider_id)
                    .validated_of::<Proto>("identity_provider_id")
                    .no_msg()
            })
            .transpose()?;

        Ok(Self {
            id,
            primary_party,
            is_deactivated: value.is_deactivated,
            identity_provider_id,
            primary_party_authentication: value.primary_party_authentication,
        })
    }
}

/// A right granted to a user.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Right {
    /// The user can administer the participant node.
    ParticipantAdmin(rights::ParticipantAdmin),
    /// The user can act as a specific party.
    CanActAs(rights::CanActAs),
    /// The user can read ledger data visible to a specific party.
    CanReadAs(rights::CanReadAs),
    /// The user can administer users and parties assigned to the same identity provider as the one
    /// of the user.
    IdentityProviderAdmin(rights::IdentityProviderAdmin),
    /// The user can read as any party on a participant
    CanReadAsAnyParty(rights::CanReadAsAnyParty),
    /// The user can prepare and execute submissions as a specific party.
    CanExecuteAs(rights::CanExecuteAs),
    /// The user can prepare and execute submissions as any party on a participant.
    CanExecuteAsAnyParty(rights::CanExecuteAsAnyParty),
    /// The user can act as any party on a participant.
    CanActAsAnyParty(rights::CanActAsAnyParty),
}

impl From<rights::ParticipantAdmin> for Right {
    fn from(value: rights::ParticipantAdmin) -> Self {
        Self::ParticipantAdmin(value)
    }
}

impl From<rights::CanActAs> for Right {
    fn from(value: rights::CanActAs) -> Self {
        Self::CanActAs(value)
    }
}

impl From<rights::CanReadAs> for Right {
    fn from(value: rights::CanReadAs) -> Self {
        Self::CanReadAs(value)
    }
}

impl From<rights::IdentityProviderAdmin> for Right {
    fn from(value: rights::IdentityProviderAdmin) -> Self {
        Self::IdentityProviderAdmin(value)
    }
}

impl From<rights::CanReadAsAnyParty> for Right {
    fn from(value: rights::CanReadAsAnyParty) -> Self {
        Self::CanReadAsAnyParty(value)
    }
}

impl From<rights::CanExecuteAs> for Right {
    fn from(value: rights::CanExecuteAs) -> Self {
        Self::CanExecuteAs(value)
    }
}

impl From<rights::CanExecuteAsAnyParty> for Right {
    fn from(value: rights::CanExecuteAsAnyParty) -> Self {
        Self::CanExecuteAsAnyParty(value)
    }
}

impl From<rights::CanActAsAnyParty> for Right {
    fn from(value: rights::CanActAsAnyParty) -> Self {
        Self::CanActAsAnyParty(value)
    }
}

impl From<Right> for proto::Right {
    fn from(value: Right) -> Self {
        use proto::right::Kind;

        Self {
            kind: Some(match value {
                Right::ParticipantAdmin(right) => Kind::ParticipantAdmin(right.into()),
                Right::CanActAs(right) => Kind::CanActAs(right.into()),
                Right::CanReadAs(right) => Kind::CanReadAs(right.into()),
                Right::IdentityProviderAdmin(right) => Kind::IdentityProviderAdmin(right.into()),
                Right::CanReadAsAnyParty(right) => Kind::CanReadAsAnyParty(right.into()),
                Right::CanExecuteAs(right) => Kind::CanExecuteAs(right.into()),
                Right::CanExecuteAsAnyParty(right) => Kind::CanExecuteAsAnyParty(right.into()),
                Right::CanActAsAnyParty(right) => Kind::CanActAsAnyParty(right.into()),
            }),
        }
    }
}

impl TryFrom<proto::Right> for Right {
    type Error = ValueError;

    fn try_from(value: proto::Right) -> Result<Self, Self::Error> {
        use proto::right::Kind;

        let kind = value.kind.required_of::<proto::Right>("kind").no_msg()?;

        match kind {
            Kind::ParticipantAdmin(right) => right.try_into().map(Self::ParticipantAdmin),
            Kind::CanActAs(right) => right.try_into().map(Self::CanActAs),
            Kind::CanReadAs(right) => right.try_into().map(Self::CanReadAs),
            Kind::IdentityProviderAdmin(right) => right.try_into().map(Self::IdentityProviderAdmin),
            Kind::CanReadAsAnyParty(right) => right.try_into().map(Self::CanReadAsAnyParty),
            Kind::CanExecuteAs(right) => right.try_into().map(Self::CanExecuteAs),
            Kind::CanExecuteAsAnyParty(right) => right.try_into().map(Self::CanExecuteAsAnyParty),
            Kind::CanActAsAnyParty(right) => right.try_into().map(Self::CanActAsAnyParty),
        }
    }
}

/// Collection of rights.
///
/// Provides convenient methods for checking the rights.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Rights(pub Vec<Right>);

impl Rights {
    /// Create new empty rights.
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Return the number of rights in the collection.
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Return `true` if the collection contains no rights.
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Create from vector.
    pub fn from_vec(rights: Vec<Right>) -> Self {
        Self(rights)
    }

    /// Convert into vector.
    pub fn into_vec(self) -> Vec<Right> {
        self.0
    }

    /// Return iterator over rights.
    pub fn iter(&self) -> impl Iterator<Item = &Right> {
        self.0.iter()
    }

    /// Returns `true` if there is a right which allows the user to act as `party`.
    pub fn can_act_as(&self, party: &PartyId) -> bool {
        self.iter().any(|right| match right {
            Right::CanActAs(r) if &r.party == party => true,
            Right::CanActAsAnyParty(_) => true,
            _ => false,
        })
    }

    /// Returns `true` if there is a right which allows the user to read as `party`.
    ///
    /// Note that `Act` right implies `Read` right.
    pub fn can_read_as(&self, party: &PartyId) -> bool {
        self.iter().any(|right| match right {
            Right::CanActAs(r) if &r.party == party => true,
            Right::CanReadAs(r) if &r.party == party => true,
            Right::CanActAsAnyParty(_) | Right::CanReadAsAnyParty(_) => true,
            _ => false,
        })
    }

    /// Returns `true` if there is a right which allows the user to execute as `party`.
    ///
    /// Note that `Act` right implies `Execute` right.
    pub fn can_execute_as(&self, party: &PartyId) -> bool {
        self.iter().any(|right| match right {
            Right::CanActAs(r) if &r.party == party => true,
            Right::CanExecuteAs(r) if &r.party == party => true,
            Right::CanActAsAnyParty(_) | Right::CanExecuteAsAnyParty(_) => true,
            _ => false,
        })
    }

    /// Returns `true` if there is a right which allows the user to act as any party.
    pub fn can_act_as_any_party(&self) -> bool {
        self.iter()
            .any(|right| matches!(right, Right::CanActAsAnyParty(_)))
    }

    /// Returns `true` if there is a right which allows the user to read as any party.
    ///
    /// Note that `Act` right implies `Read` right.
    pub fn can_read_as_any_party(&self) -> bool {
        self.iter().any(|right| {
            matches!(
                right,
                Right::CanReadAsAnyParty(_) | Right::CanActAsAnyParty(_)
            )
        })
    }

    /// Returns `true` if there is a right which allows the user to execute as any party.
    ///
    /// Note that `Act` right implies `Execute` right.
    pub fn can_execute_as_any_party(&self) -> bool {
        self.iter().any(|right| {
            matches!(
                right,
                Right::CanExecuteAsAnyParty(_) | Right::CanActAsAnyParty(_)
            )
        })
    }

    /// Returns `true` if there is a right which allows the user to administer the participant.
    pub fn is_participant_admin(&self) -> bool {
        self.iter()
            .any(|right| matches!(right, Right::ParticipantAdmin(_)))
    }

    /// Returns `true` if there is a right which allows the user to administrate the identity
    /// provider.
    pub fn is_identity_provider_admin(&self) -> bool {
        self.iter()
            .any(|right| matches!(right, Right::IdentityProviderAdmin(_)))
    }
}

impl From<Vec<Right>> for Rights {
    fn from(value: Vec<Right>) -> Self {
        Self(value)
    }
}

impl From<Rights> for Vec<Right> {
    fn from(value: Rights) -> Self {
        value.into_vec()
    }
}

impl IntoIterator for Rights {
    type Item = Right;

    type IntoIter = <Vec<Right> as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl FromIterator<Right> for Rights {
    fn from_iter<I: IntoIterator<Item = Right>>(iter: I) -> Self {
        Self(Vec::from_iter(iter))
    }
}

impl AsRef<[Right]> for Rights {
    fn as_ref(&self) -> &[Right] {
        self.0.as_ref()
    }
}

impl AsMut<[Right]> for Rights {
    fn as_mut(&mut self) -> &mut [Right] {
        self.0.as_mut()
    }
}

impl Deref for Rights {
    type Target = [Right];

    fn deref(&self) -> &Self::Target {
        self.0.deref()
    }
}

impl DerefMut for Rights {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.deref_mut()
    }
}

pub mod rights {
    use canton_types::PartyId;
    use ledger_api_proto::com::daml::ledger::api::v2::admin as proto;
    use ledger_api_value::v2::errors::{IntoValueError as _, ValueError};
    use protobuf_utils::InvalidProtoField as _;

    /// The right to administer the participant node.
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    #[non_exhaustive]
    pub struct ParticipantAdmin {}

    impl ParticipantAdmin {
        pub fn new() -> Self {
            Self {}
        }
    }

    impl From<ParticipantAdmin> for proto::right::ParticipantAdmin {
        fn from(_: ParticipantAdmin) -> Self {
            Self {}
        }
    }

    impl TryFrom<proto::right::ParticipantAdmin> for ParticipantAdmin {
        type Error = ValueError;

        fn try_from(_: proto::right::ParticipantAdmin) -> Result<Self, Self::Error> {
            Ok(Self {})
        }
    }

    /// The right to act as a specific party.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[non_exhaustive]
    pub struct CanActAs {
        /// The right to authorize commands for this party.
        pub party: PartyId,
    }

    impl CanActAs {
        pub fn new(party: PartyId) -> Self {
            Self { party }
        }
    }

    impl From<CanActAs> for proto::right::CanActAs {
        fn from(value: CanActAs) -> Self {
            Self {
                party: value.party.into(),
            }
        }
    }

    impl TryFrom<proto::right::CanActAs> for CanActAs {
        type Error = ValueError;

        fn try_from(value: proto::right::CanActAs) -> Result<Self, Self::Error> {
            let party = PartyId::new(value.party)
                .validated_of::<proto::right::CanActAs>("party")
                .no_msg()?;
            Ok(Self { party })
        }
    }

    /// The right to read ledger data visible to a specific party.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[non_exhaustive]
    pub struct CanReadAs {
        /// The right to read ledger data visible to this party.
        pub party: PartyId,
    }

    impl CanReadAs {
        pub fn new(party: PartyId) -> Self {
            Self { party }
        }
    }

    impl From<CanReadAs> for proto::right::CanReadAs {
        fn from(value: CanReadAs) -> Self {
            Self {
                party: value.party.into(),
            }
        }
    }

    impl TryFrom<proto::right::CanReadAs> for CanReadAs {
        type Error = ValueError;

        fn try_from(value: proto::right::CanReadAs) -> Result<Self, Self::Error> {
            let party = PartyId::new(value.party)
                .validated_of::<proto::right::CanReadAs>("party")
                .no_msg()?;
            Ok(Self { party })
        }
    }

    /// The right to prepare and execute submissions as a specific party.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[non_exhaustive]
    pub struct CanExecuteAs {
        /// The right to prepare and execute submissions as this party.
        ///
        /// This right does not entitle the user to perform any reads. If reading is required, a
        /// separate [`CanReadAs`] right must be added. Right to execute as a party is also implicitly
        /// contained in the [`CanActAs`] right.
        pub party: PartyId,
    }

    impl CanExecuteAs {
        pub fn new(party: PartyId) -> Self {
            Self { party }
        }
    }

    impl From<CanExecuteAs> for proto::right::CanExecuteAs {
        fn from(value: CanExecuteAs) -> Self {
            Self {
                party: value.party.into(),
            }
        }
    }

    impl TryFrom<proto::right::CanExecuteAs> for CanExecuteAs {
        type Error = ValueError;

        fn try_from(value: proto::right::CanExecuteAs) -> Result<Self, Self::Error> {
            let party = PartyId::new(value.party)
                .validated_of::<proto::right::CanExecuteAs>("party")
                .no_msg()?;
            Ok(Self { party })
        }
    }

    /// The right to administer the identity provider that the user is assigned to.
    ///
    /// It means, being able to manage users and parties that are also assigned to the same identity
    /// provider.
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    #[non_exhaustive]
    pub struct IdentityProviderAdmin {}

    impl IdentityProviderAdmin {
        pub fn new() -> Self {
            Self {}
        }
    }

    impl From<IdentityProviderAdmin> for proto::right::IdentityProviderAdmin {
        fn from(_: IdentityProviderAdmin) -> Self {
            Self {}
        }
    }

    impl TryFrom<proto::right::IdentityProviderAdmin> for IdentityProviderAdmin {
        type Error = ValueError;

        fn try_from(_: proto::right::IdentityProviderAdmin) -> Result<Self, Self::Error> {
            Ok(Self {})
        }
    }

    /// The rights of a participant's super reader.
    ///
    /// Its utility is predominantly for feeding external tools, such as PQS, continually without the
    /// need to change subscriptions as new parties pop in and out of existence.
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    #[non_exhaustive]
    pub struct CanReadAsAnyParty {}

    impl CanReadAsAnyParty {
        pub fn new() -> Self {
            Self {}
        }
    }

    impl From<CanReadAsAnyParty> for proto::right::CanReadAsAnyParty {
        fn from(_: CanReadAsAnyParty) -> Self {
            Self {}
        }
    }

    impl TryFrom<proto::right::CanReadAsAnyParty> for CanReadAsAnyParty {
        type Error = ValueError;

        fn try_from(_: proto::right::CanReadAsAnyParty) -> Result<Self, Self::Error> {
            Ok(Self {})
        }
    }

    /// The rights of a user to prepare and execute transactions as any party.
    /// Its utility is predominantly for users that perform interactive submissions
    /// on behalf of many parties.
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    #[non_exhaustive]
    pub struct CanExecuteAsAnyParty {}

    impl CanExecuteAsAnyParty {
        pub fn new() -> Self {
            Self {}
        }
    }

    impl From<CanExecuteAsAnyParty> for proto::right::CanExecuteAsAnyParty {
        fn from(_: CanExecuteAsAnyParty) -> Self {
            Self {}
        }
    }

    impl TryFrom<proto::right::CanExecuteAsAnyParty> for CanExecuteAsAnyParty {
        type Error = ValueError;

        fn try_from(_: proto::right::CanExecuteAsAnyParty) -> Result<Self, Self::Error> {
            Ok(Self {})
        }
    }

    /// The right of a user to authorize commands as any party on a participant.
    /// Its utility is predominantly for users that act on behalf of many parties.
    #[derive(Clone, Debug, PartialEq, Eq, Default)]
    #[non_exhaustive]
    pub struct CanActAsAnyParty {}

    impl CanActAsAnyParty {
        pub fn new() -> Self {
            Self {}
        }
    }

    impl From<CanActAsAnyParty> for proto::right::CanActAsAnyParty {
        fn from(_: CanActAsAnyParty) -> Self {
            Self {}
        }
    }

    impl TryFrom<proto::right::CanActAsAnyParty> for CanActAsAnyParty {
        type Error = ValueError;

        fn try_from(_: proto::right::CanActAsAnyParty) -> Result<Self, Self::Error> {
            Ok(Self {})
        }
    }
}
