// hinge.rs ---------------------------------------------------------------------------------------

use crate::fleck::SketchPoint;
use crate::simulation::{ IStagedWork, PollStatus };

/// Rotation about a fixed pin at the origin, measured from the positive x axis.
#[derive( Clone, Copy, Debug, Default, PartialEq)]
pub struct HingePose
{
    pub angle:            f64,
    pub angular_velocity: f64,
}

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum HingeError
{
    InvalidConfiguration,
    NonFiniteStep,
    Unavailable,
}

#[derive( Clone, Copy)]
enum HingeCommand
{
    Empty,
    Torque( f64),
    Candidate( Result< HingePose, HingeError>),
    Retired,
}

/// One planar rigid link driven by a constant torque for each accepted time step.
/// Length is in metres, inertia in kg m², damping in N m s/rad and step duration in seconds.
pub struct HingeLink
{
    _Length:      f64,
    _Inertia:     f64,
    _Damping:     f64,
    _StepSeconds: f64,
    _Pose:        HingePose,
    _Command:     HingeCommand,
}

impl HingeLink
{
    pub fn  New( length: f64, inertia: f64, damping: f64, stepSeconds: f64, pose: HingePose) -> Result< Self, HingeError>
    {
        if !length.is_finite() || length <= 0.0 || !inertia.is_finite() || inertia <= 0.0
            || !damping.is_finite() || damping < 0.0 || !stepSeconds.is_finite() || stepSeconds <= 0.0
            || !pose.angle.is_finite() || !pose.angular_velocity.is_finite()
        {
            return Err( HingeError::InvalidConfiguration);
        }
        return Ok( Self {
            _Length: length, _Inertia: inertia, _Damping: damping, _StepSeconds: stepSeconds,
            _Pose: pose, _Command: HingeCommand::Empty,
        });
    }

    pub fn  Pose( &self) -> HingePose { return self._Pose; }

    pub fn  Tip( &self) -> SketchPoint
    {
        let     (sin, cos) = self._Pose.angle.sin_cos();
        return SketchPoint::New( self._Length * cos, self._Length * sin);
    }

    /// Latch one actuator command in N m. The sender retains a busy offer for a later edge.
    pub fn  TryCommand( &mut self, torque: f64) -> bool
    {
        if !matches!( self._Command, HingeCommand::Empty) { return false; }
        self._Command = HingeCommand::Torque( torque);
        return true;
    }
}

impl IStagedWork for HingeLink
{
    type Error = HingeError;

    fn  CanSubmit( &self) -> bool { return matches!( self._Command, HingeCommand::Torque(_)); }

    fn  Submit( &mut self) -> Result< (), Self::Error>
    {
        let     HingeCommand::Torque( torque) = self._Command else { return Err( HingeError::Unavailable); };
        // Backward Euler for viscous drag, then integrate angle with the mean velocity.
        let     dt = self._StepSeconds;
        let     effectiveInertia = self._Inertia + dt * self._Damping;
        let     velocity = (self._Inertia * self._Pose.angular_velocity + dt * torque) / effectiveInertia;
        let     angle = self._Pose.angle + dt * (0.5 * self._Pose.angular_velocity + 0.5 * velocity);
        self._Command = HingeCommand::Candidate( if effectiveInertia.is_finite() && velocity.is_finite() && angle.is_finite()
        {
            Ok( HingePose { angle, angular_velocity: velocity })
        }
        else
        {
            Err( HingeError::NonFiniteStep)
        });
        return Ok(());
    }

    fn  Poll( &mut self) -> PollStatus< Self::Error>
    {
        return match self._Command
        {
            HingeCommand::Candidate( Ok(_)) | HingeCommand::Retired => PollStatus::CompletedOk,
            HingeCommand::Candidate( Err( error)) => PollStatus::CompletedErr( error),
            _ => PollStatus::Pending,
        };
    }

    fn  CancelPending( &mut self)
    {
        if !matches!( self._Command, HingeCommand::Empty)
        {
            self._Command = HingeCommand::Retired;
        }
    }

    fn  Publish( &mut self) -> Result< (), Self::Error>
    {
        let     HingeCommand::Candidate( candidate) = self._Command else { return Err( HingeError::Unavailable); };
        self._Pose = candidate?;
        self._Command = HingeCommand::Empty;
        return Ok(());
    }

    fn  Discard( &mut self) { self._Command = HingeCommand::Empty; }
}

//-------------------------------------------------------------------------------------------------
