// hinge.rs ---------------------------------------------------------------------------------------

use crate::fleck::SketchPoint;
use crate::flock::CpuOutputPartition;
use crate::heist::ScopedExecutor;
use crate::silo::{ Arr, Buff, USeg };
use crate::rube::{ IStagedWork, PollStatus };

// Planar linkage definitions and coupled hinge-pose calculations.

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
    // Construct HingeLink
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

    // Calculate the linkage endpoint from the current angle and link length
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

    // Submit the prepared work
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

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< Self::Error>
    {
        return match self._Command
        {
            HingeCommand::Candidate( Ok(_)) | HingeCommand::Retired => PollStatus::CompletedOk,
            HingeCommand::Candidate( Err( error)) => PollStatus::CompletedErr( error),
            _ => PollStatus::Pending,
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if !matches!( self._Command, HingeCommand::Empty)
        {
            self._Command = HingeCommand::Retired;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), Self::Error>
    {
        let     HingeCommand::Candidate( candidate) = self._Command else { return Err( HingeError::Unavailable); };
        self._Pose = candidate?;
        self._Command = HingeCommand::Empty;
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self) { self._Command = HingeCommand::Empty; }
}

impl HingeLink
{
    /// Apply a unilateral contact impulse when `penetration_depth > 0.0`.
    pub fn  ApplyContactImpulse( &self, pose: HingePose, penetration_depth: f64, restitution: f64) -> HingePose
    {
        if penetration_depth <= 0.0 || !penetration_depth.is_finite()
        {
            return pose;
        }
        let     e = restitution.clamp( 0.0, 1.0);
        let     angular_velocity = if pose.angular_velocity < 0.0 {
            -pose.angular_velocity * e
        } else {
            pose.angular_velocity
        };
        return HingePose {
            angle: pose.angle + penetration_depth,
            angular_velocity,
        };
    }
}

//-------------------------------------------------------------------------------------------------

/// Passive physical parameters for one link inside a coupled planar assembly.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct LinkSpec
{
    pub length:          f64,
    pub inertia:         f64,
    pub damping:         f64,
    pub joint_stiffness: f64,
}

#[derive( Clone, Copy, PartialEq, Eq)]
enum LinkageState
{
    Empty,
    TorqueReady,
    CandidateOk,
    CandidateErr( HingeError),
    Retired,
}

/// Multi-link coupled planar chain stepping across disjoint `CpuOutputPartition` slices.
/// Reads come exclusively from the frozen accepted `Poses` snapshot; writes land in `Candidate`
/// and become visible transactionally on `Publish`.
pub struct CoupledLinkage
{
    _Specs:       Buff< LinkSpec>,
    _StepSeconds: f64,
    _Workers:     u32,
    _Poses:       Buff< HingePose>,
    _Candidate:   Buff< HingePose>,
    _Torques:     Buff< f64>,
    _State:       LinkageState,
}

impl CoupledLinkage
{
    // Construct CoupledLinkage
    pub fn  New(
        specs: Arr< '_, LinkSpec>, initial: Arr< '_, HingePose>, stepSeconds: f64, workers: u32,
    ) -> Result< Self, HingeError>
    {
        if specs.Len() == 0
            || specs.Len() != initial.Len()
            || !stepSeconds.is_finite()
            || stepSeconds <= 0.0
        {
            return Err( HingeError::InvalidConfiguration);
        }
        let     validSpecs = specs.USeg().Span( |i| {
            let     s = specs[i];
            let     p = initial[i];
            return s.length.is_finite() && s.length > 0.0
                && s.inertia.is_finite() && s.inertia > 0.0
                && s.damping.is_finite() && s.damping >= 0.0
                && s.joint_stiffness.is_finite() && s.joint_stiffness >= 0.0
                && p.angle.is_finite() && p.angular_velocity.is_finite();
        });
        if !validSpecs
        {
            return Err( HingeError::InvalidConfiguration);
        }
        let     n = specs.Len();
        return Ok( Self {
            _Specs:       Buff::FromArr( specs),
            _StepSeconds: stepSeconds,
            _Workers:     workers.max( 1),
            _Poses:       Buff::FromArr( initial),
            _Candidate:   Buff::FromArr( initial),
            _Torques:     Buff::FromDispenser( n, |_| 0.0),
            _State:       LinkageState::Empty,
        });
    }

    // Link count
    #[inline]
    pub fn  LinkCount( &self) -> u32 { return self._Specs.Size(); }

    #[inline]
    pub fn  Poses( &self) -> Arr< '_, HingePose> { return self._Poses.Arr(); }

    /// Forward-kinematics world joint positions from the pin origin through the final link tip.
    pub fn  TipPositions( &self) -> Buff< SketchPoint>
    {
        let     n = self._Specs.Size();
        let     mut out = Buff::FromDispenser( n, |_| SketchPoint::New( 0.0, 0.0));
        let     mut mutOut = out.MutArr();
        let     mut x = 0.0f64;
        let     mut y = 0.0f64;
        USeg::FromLen( n).Traverse( |i| {
            let     ( sin, cos) = self._Poses[i].angle.sin_cos();
            x += self._Specs[i].length * cos;
            y += self._Specs[i].length * sin;
            mutOut[i] = SketchPoint::New( x, y);
        });
        return out;
    }

    /// Latches one vector of per-link torques (N m) when the linkage is idle.
    pub fn  TryCommand( &mut self, torques: Arr< '_, f64>) -> bool
    {
        if !matches!( self._State, LinkageState::Empty) || torques.Len() != self._Specs.Size()
        {
            return false;
        }
        let     mut dst = self._Torques.MutArr();
        USeg::FromLen( torques.Len()).Traverse( |i| dst[i] = torques[i]);
        self._State = LinkageState::TorqueReady;
        return true;
    }
}

impl IStagedWork for CoupledLinkage
{
    type Error = HingeError;

    fn  CanSubmit( &self) -> bool { return matches!( self._State, LinkageState::TorqueReady); }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), Self::Error>
    {
        if !self.CanSubmit()
        {
            return Err( HingeError::Unavailable);
        }
        let     n = self._Specs.Size();
        let     dt = self._StepSeconds;
        let     specs = self._Specs.Arr();
        let     poses = self._Poses.Arr();
        let     torques = self._Torques.Arr();
        let     executor = ScopedExecutor::New( self._Workers);

        CpuOutputPartition::New( 0, self._Candidate.MutArr()).ForEachScoped( &executor, |idx, outPose| {
            let     spec = specs[idx];
            let     cur = poses[idx];
            let     leftSpring = if idx > 0
            {
                spec.joint_stiffness * ( poses[idx - 1].angle - cur.angle)
            }
            else
            {
                0.0
            };
            let     rightSpring = if idx + 1 < n
            {
                specs[idx + 1].joint_stiffness * ( poses[idx + 1].angle - cur.angle)
            }
            else
            {
                0.0
            };
            let     netTorque = torques[idx] + leftSpring + rightSpring;
            let     effInertia = spec.inertia + dt * spec.damping;
            let     velocity = ( spec.inertia * cur.angular_velocity + dt * netTorque) / effInertia;
            let     angle = cur.angle + dt * ( 0.5 * cur.angular_velocity + 0.5 * velocity);
            *outPose = HingePose { angle, angular_velocity: velocity };
        });

        let     allFinite = self._Candidate.Arr().USeg().Span( |i| {
            let     p = self._Candidate[i];
            return p.angle.is_finite() && p.angular_velocity.is_finite();
        });
        self._State = if allFinite
        {
            LinkageState::CandidateOk
        }
        else
        {
            LinkageState::CandidateErr( HingeError::NonFiniteStep)
        };
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< Self::Error>
    {
        return match self._State
        {
            LinkageState::CandidateOk | LinkageState::Retired => PollStatus::CompletedOk,
            LinkageState::CandidateErr( err) => PollStatus::CompletedErr( err),
            _ => PollStatus::Pending,
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        if !matches!( self._State, LinkageState::Empty)
        {
            self._State = LinkageState::Retired;
        }
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), Self::Error>
    {
        if !matches!( self._State, LinkageState::CandidateOk)
        {
            return Err( HingeError::Unavailable);
        }
        core::mem::swap( &mut self._Poses, &mut self._Candidate);
        self._State = LinkageState::Empty;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State = LinkageState::Empty;
    }
}

//-------------------------------------------------------------------------------------------------
