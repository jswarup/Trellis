//-- driver.rs ------------------------------------------------------------------------------------
//--------------------------------------------------------------------------------------------------

use crate::crew::hub::{ AsNodeId, CrewHub };
use crate::crew::protocol::{ CoSimAction, ProtocolMessage, REG_NODE_ID, REG_RX_COUNT, REG_RX_DATA, REG_STATUS, REG_TX_DATA, STATUS_RX_READY, STATUS_TX_READY };
use crate::silo::{ Arr, Buff, MutArr };
use crate::rube::{ IStagedWork, PollStatus };
use std::sync::Arc;

// Guest Crew MMIO access and staged receive/DMA work for co-simulation.

//-------------------------------------------------------------------------------------------------
/// Guest driver holding its Crew hub handle, node ID, and memory-mapped peripheral base address.
/// Issues Crew transactions against the co-simulation peripheral at 0x50000000 by default.
pub struct ZephyrCrewDriver
{
    _hub:       Arc< CrewHub>,
    _node_id:   u32,
    _base_addr: u64,
}

impl ZephyrCrewDriver
{
    pub const DEFAULT_BASE_ADDR: u64 = 0x50000000;

    // Construct ZephyrCrewDriver
    pub fn  new( hub: Arc< CrewHub>, node: impl AsNodeId) -> Self
    {
        Self {
            _hub:       hub,
            _node_id:   node.AsNodeId(),
            _base_addr: Self::DEFAULT_BASE_ADDR,
        }
    }

    // Construct with base addr
    pub fn  with_base_addr( hub: Arc< CrewHub>, node: impl AsNodeId, base_addr: u64) -> Self
    {
        Self {
            _hub:       hub,
            _node_id:   node.AsNodeId(),
            _base_addr: base_addr,
        }
    }

    // Send a co-simulation bus read and return the reply value
    #[inline]
    pub fn  reg_read( &self, offset: u32) -> u32
    {
        let     req = ProtocolMessage {
            _ActionId:        CoSimAction::ReadBusDword as i32,
            _Addr:            self._base_addr | ( offset as u64),
            _Value:           0,
            _PeripheralIndex: 0,
        };
        let     resp = self._hub.handle_request( &self._node_id, &req);
        resp.value() as u32
    }

    // Send a co-simulation bus write to the peripheral address
    #[inline]
    pub fn  reg_write( &self, offset: u32, val: u32)
    {
        let     req = ProtocolMessage {
            _ActionId:        CoSimAction::WriteBusByte as i32,
            _Addr:            self._base_addr | ( offset as u64),
            _Value:           val as u64,
            _PeripheralIndex: 0,
        };
        self._hub.handle_request( &self._node_id, &req);
    }

    pub fn  get_node_id( &self) -> u32
    {
        self.reg_read( REG_NODE_ID)
    }

    pub fn  get_status( &self) -> u32
    {
        self.reg_read( REG_STATUS)
    }

    pub fn  rx_count( &self) -> u32
    {
        self.reg_read( REG_RX_COUNT)
    }

    /// Drive this guest's RX_DATA register through a Rube command controller.
    pub fn  ReceiveSlot( &self) -> CrewReceiveSlot< '_>
    {
        return CrewReceiveSlot { _Driver: self, _State: ReceiveState::Idle, _Byte: None };
    }

    /// Drive one bounded multi-byte DMA transfer from this guest's RX FIFO through Rube.
    pub fn  DmaReceiveSlot( &self, byteLen: u32) -> Result< CrewDmaSlot< '_>, CrewReceiveError>
    {
        if byteLen == 0
        {
            return Err( CrewReceiveError::Unavailable);
        }
        return Ok( CrewDmaSlot {
            _Driver:  self,
            _ByteLen: byteLen,
            _State:   ReceiveState::Idle,
            _Block:   None,
        });
    }

    // Send the message or payload
    pub fn  send( &self, data: Arr< '_, u8>) -> usize
    {
        let     mut sent = 0u32;
        data.USeg().Span( |i| {
            // Wait for TX ready (in memory simulation, always ready)
            if ( self.get_status() & STATUS_TX_READY) != 0
            {
                self.reg_write( REG_TX_DATA, data[i] as u32);
                sent += 1;
                true
            }
            else
            {
                false
            }
        });
        sent as usize
    }

    // Receive the next available payload
    pub fn  recv( &self, mut buf: MutArr< '_, u8>) -> usize
    {
        let     mut count = 0u32;
        while count < buf.Len()
        {
            if ( self.get_status() & STATUS_RX_READY) != 0
            {
                let     val = self.reg_read( REG_RX_DATA);
                buf[count] = ( val & 0xFF) as u8;
                count += 1;
            }
            else
            {
                break;
            }
        }
        count as usize
    }
}

//--------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrewReceiveError
{
    Offline,
    Unavailable,
}

#[derive( Clone, Copy, PartialEq, Eq)]
enum ReceiveState
{
    Idle,
    Pending,
    Ready,
    Retired,
}

/// Poll observes FIFO availability. Only transfer consumes the oldest byte, and the caller
/// must take that byte before another transaction can be admitted.
pub struct CrewReceiveSlot< 'a>
{
    _Driver: &'a ZephyrCrewDriver,
    _State:  ReceiveState,
    _Byte:   Option< u8>,
}

impl CrewReceiveSlot< '_>
{
    // Take byte
    pub fn  TakeByte( &mut self) -> Option< u8> { return self._Byte.take(); }
}

impl IStagedWork for CrewReceiveSlot< '_>
{
    type Error = CrewReceiveError;

    fn  CanSubmit( &self) -> bool { return self._State == ReceiveState::Idle && self._Byte.is_none(); }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), Self::Error>
    {
        if !self.CanSubmit() { return Err( CrewReceiveError::Unavailable); }
        self._State = ReceiveState::Pending;
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< Self::Error>
    {
        if matches!( self._State, ReceiveState::Ready | ReceiveState::Retired) { return PollStatus::CompletedOk; }
        if self._State == ReceiveState::Idle { return PollStatus::Pending; }
        if !self._Driver._hub.IsNodeOnline( self._Driver._node_id)
        {
            return PollStatus::CompletedErr( CrewReceiveError::Offline);
        }
        if self._Driver._hub.NodeRxCount( self._Driver._node_id) == 0 { return PollStatus::Pending; }
        self._State = ReceiveState::Ready;
        return PollStatus::CompletedOk;
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        // Observing readiness issues no bus access. Retirement can complete on the next drain edge.
        self._State = ReceiveState::Retired;
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), Self::Error>
    {
        if self._State != ReceiveState::Ready { return Err( CrewReceiveError::Unavailable); }
        if !self._Driver._hub.IsNodeOnline( self._Driver._node_id) { return Err( CrewReceiveError::Offline); }
        self._Byte = Some( self._Driver._hub.TryReadRxData( self._Driver._node_id)
            .ok_or( CrewReceiveError::Unavailable)?);
        self._State = ReceiveState::Idle;
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self) { self._State = ReceiveState::Idle; }
}

/// Bounded multi-byte DMA transfer slot: waits without popping until `byteLen` RX bytes exist,
/// then transfers the full frame atomically into host storage on `Publish`.
pub struct CrewDmaSlot< 'a>
{
    _Driver:  &'a ZephyrCrewDriver,
    _ByteLen: u32,
    _State:   ReceiveState,
    _Block:   Option< Buff< u8>>,
}

impl CrewDmaSlot< '_>
{
    #[inline]
    pub fn  ByteLen( &self) -> u32 { return self._ByteLen; }

    // Take block
    pub fn  TakeBlock( &mut self) -> Option< Buff< u8>> { return self._Block.take(); }
}

impl IStagedWork for CrewDmaSlot< '_>
{
    type Error = CrewReceiveError;

    fn  CanSubmit( &self) -> bool
    {
        return self._State == ReceiveState::Idle && self._Block.is_none();
    }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), Self::Error>
    {
        if !self.CanSubmit()
        {
            return Err( CrewReceiveError::Unavailable);
        }
        self._State = ReceiveState::Pending;
        return Ok( ());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< Self::Error>
    {
        if matches!( self._State, ReceiveState::Ready | ReceiveState::Retired)
        {
            return PollStatus::CompletedOk;
        }
        if self._State == ReceiveState::Idle
        {
            return PollStatus::Pending;
        }
        if !self._Driver._hub.IsNodeOnline( self._Driver._node_id)
        {
            return PollStatus::CompletedErr( CrewReceiveError::Offline);
        }
        if self._Driver._hub.NodeRxCount( self._Driver._node_id) < self._ByteLen
        {
            return PollStatus::Pending;
        }
        self._State = ReceiveState::Ready;
        return PollStatus::CompletedOk;
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        self._State = ReceiveState::Retired;
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), Self::Error>
    {
        if self._State != ReceiveState::Ready
        {
            return Err( CrewReceiveError::Unavailable);
        }
        if !self._Driver._hub.IsNodeOnline( self._Driver._node_id)
        {
            return Err( CrewReceiveError::Offline);
        }
        let     block = self._Driver._hub
            .TryReadRxBlock( self._Driver._node_id, self._ByteLen)
            .ok_or( CrewReceiveError::Unavailable)?;
        self._Block = Some( block);
        self._State = ReceiveState::Idle;
        return Ok( ());
    }

    // Discard the staged result
    fn  Discard( &mut self)
    {
        self._State = ReceiveState::Idle;
    }
}

//-------------------------------------------------------------------------------------------------
