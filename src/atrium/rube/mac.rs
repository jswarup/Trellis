//-- mac.rs ----------------------------------------------------------------------------------------------------------
//! Synthesizable Q16.16 signed fixed-point multiply-accumulate (MAC) + ReLU coroutine hardware tile
//! for verifying neural affine layers against declared fixed-point precision in `rube::SimEngine`.

use crate::rube::coro_kernel::CoroPorts;
use crate::rube::engine::SimEngine;
use crate::rube::layout::Layout;
use crate::rube::port::{ ModuleId, PortDesc, PortId };
use crate::stalks::Coro;

// Q16.16 fixed-point multiply-accumulate/ReLU hardware tile for affine co-simulation.

//------------------------------------------------------------------------------------------------------------------

pub const K_Q16_SCALE: f64 = 65536.0;

// Float to q16
#[inline]
pub fn  FloatToQ16( value: f32) -> i32
{
    let     scaled = ( f64::from( value) * K_Q16_SCALE).round();
    return scaled.clamp( f64::from( i32::MIN), f64::from( i32::MAX)) as i32;
}

// Q16 to float
#[inline]
pub fn  Q16ToFloat( raw: i32) -> f32
{
    return ( f64::from( raw) / K_Q16_SCALE) as f32;
}

//------------------------------------------------------------------------------------------------------------------

/// Coroutine circuit tile performing signed Q16.16 multiply-accumulate and ReLU.
#[derive( Copy, Clone, Debug)]
pub struct FixedPointMacTile
{
    _Id:        ModuleId,
    _LoadBias:  PortId,
    _MacEnable: PortId,
    _ActQ16:    PortId,
    _WeightQ16: PortId,
    _BiasQ16:   PortId,
    _AccQ16:    PortId,
    _ReluQ16:   PortId,
    _ValidOut:  PortId,
}

impl FixedPointMacTile
{
    // Construct FixedPointMacTile
    pub fn  New( layout: &mut Layout, name: &str) -> Self
    {
        return Self::WithParent( layout, name, ModuleId::None());
    }

    // Construct with parent
    pub fn  WithParent( layout: &mut Layout, name: &str, parent: ModuleId) -> Self
    {
        let     inDescs = [
            PortDesc::Bool( "load_bias"),
            PortDesc::Bool( "mac_en"),
            PortDesc::U32( "act_q16"),
            PortDesc::U32( "weight_q16"),
            PortDesc::U32( "bias_q16"),
        ];
        let     outDescs = [
            PortDesc::U32( "acc_q16"),
            PortDesc::U32( "relu_q16"),
            PortDesc::Bool( "valid_out"),
        ];
        let     id = layout.AddCoroModule(
            name,
            parent,
            &inDescs[..],
            &outDescs[..],
            || {
                Coro::New( move |yielder, mut inPorts: CoroPorts| {
                    let     mut accQ32: i64 = 0;
                    let     mut valid = false;
                    loop
                    {
                        if inPorts.GetBool( 0)
                        {
                            let     bias = ( inPorts[4usize] as u32) as i32;
                            accQ32 = i64::from( bias) << 16;
                            valid = true;
                        }
                        if inPorts.GetBool( 1)
                        {
                            let     act = ( inPorts[2usize] as u32) as i32;
                            let     weight = ( inPorts[3usize] as u32) as i32;
                            accQ32 = accQ32.saturating_add( i64::from( act) * i64::from( weight));
                            valid = true;
                        }
                        let     rounded = ( ( accQ32 + ( 1i64 << 15)) >> 16)
                            .clamp( i64::from( i32::MIN), i64::from( i32::MAX)) as i32;
                        let     relu = if rounded > 0 { rounded } else { 0 };
                        let     mut out = CoroPorts::New();
                        out.Push( u64::from( rounded as u32));
                        out.Push( u64::from( relu as u32));
                        out.Push( u64::from( valid));
                        inPorts = yielder.Suspend( out);
                    }
                })
            },
        );
        return Self {
            _Id:        id,
            _LoadBias:  layout.InPort( id, 0),
            _MacEnable: layout.InPort( id, 1),
            _ActQ16:    layout.InPort( id, 2),
            _WeightQ16: layout.InPort( id, 3),
            _BiasQ16:   layout.InPort( id, 4),
            _AccQ16:    layout.OutPort( id, 0),
            _ReluQ16:   layout.OutPort( id, 1),
            _ValidOut:  layout.OutPort( id, 2),
        };
    }

    #[inline] pub const fn Id( &self) -> ModuleId { return self._Id; }
    #[inline] pub const fn LoadBias( &self) -> PortId { return self._LoadBias; }
    #[inline] pub const fn MacEnable( &self) -> PortId { return self._MacEnable; }
    #[inline] pub const fn ActQ16( &self) -> PortId { return self._ActQ16; }
    #[inline] pub const fn WeightQ16( &self) -> PortId { return self._WeightQ16; }
    #[inline] pub const fn BiasQ16( &self) -> PortId { return self._BiasQ16; }
    #[inline] pub const fn AccQ16( &self) -> PortId { return self._AccQ16; }
    #[inline] pub const fn ReluQ16( &self) -> PortId { return self._ReluQ16; }
    #[inline] pub const fn ValidOut( &self) -> PortId { return self._ValidOut; }

    // Drive bias-load inputs while disabling multiply-accumulate for the cycle
    pub fn  DriveBias( &self, engine: &mut SimEngine, biasQ16: i32)
    {
        engine.SetBool( self._LoadBias, true);
        engine.SetBool( self._MacEnable, false);
        engine.SetU32( self._BiasQ16, biasQ16 as u32);
    }

    // Drive fixed-point activation and weight inputs with an optional bias load
    pub fn  DriveMac( &self, engine: &mut SimEngine, actQ16: i32, weightQ16: i32, alsoLoadBias: Option< i32>)
    {
        engine.SetBool( self._LoadBias, alsoLoadBias.is_some());
        if let Some( bias) = alsoLoadBias
        {
            engine.SetU32( self._BiasQ16, bias as u32);
        }
        engine.SetBool( self._MacEnable, true);
        engine.SetU32( self._ActQ16, actQ16 as u32);
        engine.SetU32( self._WeightQ16, weightQ16 as u32);
    }

    // Read acc q16
    #[inline]
    pub fn  ReadAccQ16( &self, engine: &SimEngine) -> i32
    {
        return engine.GetU32( self._AccQ16) as i32;
    }

    // Read ReLU q16
    #[inline]
    pub fn  ReadReluQ16( &self, engine: &SimEngine) -> i32
    {
        return engine.GetU32( self._ReluQ16) as i32;
    }
}

//------------------------------------------------------------------------------------------------------------------
