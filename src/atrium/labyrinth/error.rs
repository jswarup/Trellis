// error.rs ---------------------------------------------------------------------------------------
use crate::fresco::ShapeError;
use crate::swarm::traits::SwarmError;
use core::fmt;

// Labyrinth error kinds and diagnostic messages shared by model and backend operations.

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabyrinthErrorKind
{
    InvalidDimension,
    ShapeOverflow,
    ByteSizeOverflow,
    ElementCountMismatch,
    BufferTooSmall,
    NonFiniteValue,
    Cancelled,
    BackendUnavailable,
    BackendExecution,
}

//-------------------------------------------------------------------------------------------------

/// Error value pairing a Labyrinth failure category with its diagnostic message.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct LabyrinthError
{
    _Kind:    LabyrinthErrorKind,
    _Message: String,
}

impl LabyrinthError
{
    // Construct LabyrinthError
    pub fn  New( kind: LabyrinthErrorKind, message: impl Into< String>) -> Self
    {
        return Self {
            _Kind:    kind,
            _Message: message.into(),
        };
    }

    #[inline]
    pub fn  Kind( &self) -> LabyrinthErrorKind
    {
        return self._Kind;
    }

    #[inline]
    pub fn  Message( &self) -> &str
    {
        return &self._Message;
    }
}

//-------------------------------------------------------------------------------------------------

impl fmt::Display for LabyrinthError
{
    // Format the workload error kind and message
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result
    {
        return write!( f, "{:?}: {}", self._Kind, self._Message);
    }
}

impl std::error::Error for LabyrinthError
{
}

impl From< ShapeError> for LabyrinthError
{
    // Convert the source value into the destination representation
    fn  from( err: ShapeError) -> Self
    {
        let     kind = match err
        {
            ShapeError::Overflow => LabyrinthErrorKind::ShapeOverflow,
            _ => LabyrinthErrorKind::InvalidDimension,
        };
        return Self::New( kind, err.to_string());
    }
}

impl From< SwarmError> for LabyrinthError
{
    // Convert the source value into the destination representation
    fn  from( err: SwarmError) -> Self
    {
        let     kind = match err.Kind()
        {
            crate::swarm::traits::SwarmErrorKind::DeviceUnavailable
            | crate::swarm::traits::SwarmErrorKind::UnsupportedBackend =>
            {
                LabyrinthErrorKind::BackendUnavailable
            }
            crate::swarm::traits::SwarmErrorKind::BufferError =>
            {
                LabyrinthErrorKind::BufferTooSmall
            }
            _ => LabyrinthErrorKind::BackendExecution,
        };
        return Self::New( kind, err.to_string());
    }
}

//-------------------------------------------------------------------------------------------------
