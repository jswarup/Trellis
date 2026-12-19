// host_node.rs --------------------------------------------------------------------------------
// src/karst/host_node.rs
use crate::karst::address::{ DecodeLocalWord, MemoryFault };
use crate::karst::config::K_MEM_CHAN_CAPACITY;
use crate::karst::config::{ K_DIE_ADDR_BIT, K_HOSTS_PER_HIND };
use crate::karst::link::{ KarstFlit, KarstLinkChannel };
use crate::silo::fifo::Fifo;

// Host request/response queues, outstanding transactions, and traffic counters.

//-------------------------------------------------------------------------------------------------
/// Host request record containing a byte address, data word, and read/write direction.
#[derive( Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HostTransaction
{
    pub _Addr: u32,
    pub _Data: u32,
    pub _IsWrite: bool,
}

//-------------------------------------------------------------------------------------------------
/// Host read result or failed read/write completion record carrying the address, response data, and optional memory fault.
/// Use Data() to inspect the success data or fault.
#[derive( Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HostResponse
{
    pub _Addr: u32,
    pub _Data: u32,
    _Fault: Option< MemoryFault>,
}

impl HostResponse
{
    // Construct from flit
    pub fn FromFlit( flit: KarstFlit) -> Self
    {
        let fault = flit.ResponseFault();
        Self {
            _Addr: flit._Addr,
            _Data: if fault.is_none() { flit._Data } else { 0 },
            _Fault: fault,
        }
    }

    pub fn Fault( &self) -> Option< MemoryFault>
    {
        self._Fault
    }

    pub fn Data( &self) -> Result< u32, MemoryFault>
    {
        match self._Fault
        {
            Some( fault) => Err( fault),
            None => Ok( self._Data),
        }
    }
}

//-------------------------------------------------------------------------------------------------
/// Snapshot record of host traffic and posted read/write request counters.
#[derive( Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HostStats
{
    pub _TxCount: u32,
    pub _RxCount: u32,
    pub _WritesPosted: u32,
    pub _ReadsPosted: u32,
}

//-------------------------------------------------------------------------------------------------
/// Owns the active, transmit, and receive request queues for one KarstFore IO chiplet.
/// Exposes primary and cross-home KarstLink interfaces (Link0 and Link1).
pub struct KarstHostNode
{
    _host_id: u32,
    _active_queue: Fifo< HostTransaction, 16>,
    _tx_queue: Fifo< HostTransaction, 32>,
    _rx_queue: Fifo< HostResponse, 32>,
    _stats: HostStats,
    _last_l0_tx_presented: bool,
    _last_l1_tx_presented: bool,
    _presented_is_l1: bool,
    // Outbound link signals
    _L0TxValid: bool,
    _L0TxData: u64,
    _L0RxReady: bool,
    _L1TxValid: bool,
    _L1TxData: u64,
    _L1RxReady: bool,
}
impl KarstHostNode
{
    // Construct KarstHostNode
    pub fn  new( host_id: u32) -> Self
    {
        Self {
            _host_id: host_id,
            _active_queue: Fifo::New(),
            _tx_queue: Fifo::New(),
            _rx_queue: Fifo::New(),
            _stats: HostStats::default(),
            _last_l0_tx_presented: false,
            _last_l1_tx_presented: false,
            _presented_is_l1: false,
            _L0TxValid: false,
            _L0TxData: 0,
            _L0RxReady: true,
            _L1TxValid: false,
            _L1TxData: 0,
            _L1RxReady: true,
        }
    }
    #[inline]
    pub fn  link0( &self) -> KarstLinkChannel
    {
        KarstLinkChannel::new_with(
            self._L0TxValid,
            self._L0TxData,
            self._L0RxReady,
        )
    }
    #[inline]
    pub fn  link1( &self) -> KarstLinkChannel
    {
        KarstLinkChannel::new_with(
            self._L1TxValid,
            self._L1TxData,
            self._L1RxReady,
        )
    }
    #[inline]
    pub fn  host_id( &self) -> u32
    {
        self._host_id
    }
    #[inline]
    pub fn  stats( &self) -> HostStats
    {
        self._stats
    }

    // Post write
    pub fn  post_write( &mut self, addr: u32, data: u32) -> Result< (), &'static str> {
        DecodeLocalWord( addr, K_MEM_CHAN_CAPACITY).map_err( MemoryFault::Message)?;
        if !self._tx_queue.IsFull() {
            self._tx_queue.PushBack( HostTransaction {
                _Addr: addr,
                _Data: data,
                _IsWrite: true,
            });
            self._stats._WritesPosted += 1;
            Ok( ())
        } else {
            Err( "Host TX queue is full")
        }
    }

    // Post read
    pub fn  post_read( &mut self, addr: u32) -> Result< (), &'static str> {
        DecodeLocalWord( addr, K_MEM_CHAN_CAPACITY).map_err( MemoryFault::Message)?;
        if !self._tx_queue.IsFull() {
            self._tx_queue.PushBack( HostTransaction {
                _Addr: addr,
                _Data: 0,
                _IsWrite: false,
            });
            self._stats._ReadsPosted += 1;
            Ok( ())
        } else {
            Err( "Host TX queue is full")
        }
    }
    pub fn  has_responses( &self) -> bool
    {
        !self._rx_queue.IsEmpty()
    }

    // Pop response
    pub fn  pop_response( &mut self, out: &mut HostResponse) -> bool
    {
        if !self._rx_queue.IsEmpty()
            && let      Some( resp) = self._rx_queue.PopFront()
        {
            *out = resp;
            return true;
        }
        false
    }

    // Execute one bounded step
    pub fn  step(
        &mut self, l0_tx_ready: bool, l0_rx_valid: bool, l0_rx_data: u64, l1_tx_ready: bool,
        l1_rx_valid: bool, l1_rx_data: u64,
    )
    {
        // 1. Check completion of previous TX
        if self._last_l0_tx_presented
            && l0_tx_ready
            && !self._active_queue.IsEmpty()
            && !self._presented_is_l1 {
            self._active_queue.PopFront();
            self._stats._TxCount += 1;
        }
        if self._last_l1_tx_presented
            && l1_tx_ready
            && !self._active_queue.IsEmpty()
            && self._presented_is_l1 {
            self._active_queue.PopFront();
            self._stats._TxCount += 1;
        }
        // 2. Sample incoming responses from Link0
        if l0_rx_valid && self._L0RxReady {
            let     flit = KarstFlit::Unpack( l0_rx_data);
            assert!( self._rx_queue.PushBack( HostResponse::FromFlit( flit)));
            self._stats._RxCount += 1;
        }
        // 3. Sample incoming responses from Link1
        if l1_rx_valid && self._L1RxReady {
            let     flit = KarstFlit::Unpack( l1_rx_data);
            assert!( self._rx_queue.PushBack( HostResponse::FromFlit( flit)));
            self._stats._RxCount += 1;
        }
        // 4. Fetch new transactions from staging queue
        while !self._tx_queue.IsEmpty() && !self._active_queue.IsFull() {
            let     tx = self._tx_queue.PopFront().unwrap();
            self._active_queue.PushBack( tx);
        }
        // 5. Present outgoing request
        let     mut l0_tx_valid = false;
        let     mut l0_tx_data = 0u64;
        let     mut l1_tx_valid = false;
        let     mut l1_tx_data = 0u64;
        if !self._active_queue.IsEmpty() {
            let     tx = *self._active_queue.Front().unwrap();
            let     raw = KarstFlit::Pack( tx._Addr, tx._Data, self._host_id as u8, tx._IsWrite);
            let     target_die = ( tx._Addr >> K_DIE_ADDR_BIT) & 1;
            let     primary_die = if self._host_id < ( K_HOSTS_PER_HIND as u32) {
                0
            } else {
                1
            };
            if target_die == primary_die {
                l0_tx_valid = true;
                l0_tx_data = raw;
                self._presented_is_l1 = false;
            } else {
                l1_tx_valid = true;
                l1_tx_data = raw;
                self._presented_is_l1 = true;
            }
        }
        self._last_l0_tx_presented = l0_tx_valid;
        self._last_l1_tx_presented = l1_tx_valid;
        self._L0TxValid = l0_tx_valid;
        self._L0TxData = l0_tx_data;
        let     rx_slots = self._rx_queue.Capacity() - self._rx_queue.Size();
        self._L0RxReady = rx_slots >= 2;
        self._L1TxValid = l1_tx_valid;
        self._L1TxData = l1_tx_data;
        self._L1RxReady = rx_slots >= 2;
    }
}

//-------------------------------------------------------------------------------------------------
