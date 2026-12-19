// noc.rs --------------------------------------------------------------------------------------
// src/karst/noc.rs
use crate::karst::config::{ K_DIE_ADDR_BIT, K_HOSTS_PER_FABRIC, K_HOSTS_PER_HIND, K_INTERDIE_PORT_BASE, K_KL_PORTS_PER_HIND, K_MC_ADDR_MASK, K_MC_ADDR_SHIFT, K_MC_PORTS_PER_HIND };
use crate::karst::link::{ KarstFlit, KarstLinkChannel };
use crate::silo::{fifo::Fifo, USeg};

// Bounded crossbar queues, address decoding, and local/inter-die request routing.

//-------------------------------------------------------------------------------------------------
/// Snapshot record of current ingress, egress, memory-request, and memory-response queue occupancy.
#[derive( Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct KarstNocQueueDepths
{
    pub _KlIngress: [u32; K_KL_PORTS_PER_HIND],
    pub _KlEgress: [u32; K_KL_PORTS_PER_HIND],
    pub _McRequest: [u32; K_MC_PORTS_PER_HIND],
    pub _McResponse: [u32; K_MC_PORTS_PER_HIND],
}

//-------------------------------------------------------------------------------------------------
/// Owns the queues and handshake state for the KarstHind MemFabric crossbar.
/// Routes ten KarstLink ports (KL0..KL9) and four local memory controllers (MC0..MC3)
/// using address decoding, 1 kB striped memory interleaving, and inter-die routing.
pub struct KarstNoc
{
    _die_id: u32,
    // Internal queues
    _mc_req_queue: [Fifo< u64, 16>; K_MC_PORTS_PER_HIND],
    _kl_tx_queue: [Fifo< u64, 16>; K_KL_PORTS_PER_HIND],
    _kl_rx_queue: [Fifo< u64, 16>; K_KL_PORTS_PER_HIND],
    _mc_resp_queue: [Fifo< u64, 16>; K_MC_PORTS_PER_HIND],
    // Output registers
    _last_mc_req_presented: [bool; K_MC_PORTS_PER_HIND],
    _last_kl_tx_presented: [bool; K_KL_PORTS_PER_HIND],
    // Current output signals
    _KlRxReady: [bool; K_KL_PORTS_PER_HIND],
    _KlTxValid: [bool; K_KL_PORTS_PER_HIND],
    _KlTxData: [u64; K_KL_PORTS_PER_HIND],
    _McReqValid: [bool; K_MC_PORTS_PER_HIND],
    _McReqData: [u64; K_MC_PORTS_PER_HIND],
    _McRespReady: [bool; K_MC_PORTS_PER_HIND],
}
impl KarstNoc
{
    // Construct KarstNoc
    pub fn  new( die_id: u32) -> Self
    {
        let     mut noc = Self {
            _die_id: die_id,
            _mc_req_queue: [Fifo::New(), Fifo::New(), Fifo::New(), Fifo::New()],
            _kl_tx_queue: [
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
            ],
            _kl_rx_queue: [
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
                Fifo::New(),
            ],
            _mc_resp_queue: [Fifo::New(), Fifo::New(), Fifo::New(), Fifo::New()],
            _last_mc_req_presented: [false; K_MC_PORTS_PER_HIND],
            _last_kl_tx_presented: [false; K_KL_PORTS_PER_HIND],
            _KlRxReady: [true; K_KL_PORTS_PER_HIND],
            _KlTxValid: [false; K_KL_PORTS_PER_HIND],
            _KlTxData: [0; K_KL_PORTS_PER_HIND],
            _McReqValid: [false; K_MC_PORTS_PER_HIND],
            _McReqData: [0; K_MC_PORTS_PER_HIND],
            _McRespReady: [true; K_MC_PORTS_PER_HIND],
        };
        noc.update_outputs();
        noc
    }
    #[inline]
    pub fn  die_id( &self) -> u32
    {
        self._die_id
    }
    #[inline]
    pub fn  kl_rx_ready( &self, port: usize) -> bool
    {
        self._KlRxReady[port]
    }
    #[inline]
    pub fn  kl_tx_valid( &self, port: usize) -> bool
    {
        self._KlTxValid[port]
    }
    #[inline]
    pub fn  kl_tx_data( &self, port: usize) -> u64
    {
        self._KlTxData[port]
    }
    #[inline]
    pub fn  kl_tx_channel( &self, port: usize) -> KarstLinkChannel
    {
        KarstLinkChannel::new_with(
            self._KlTxValid[port],
            self._KlTxData[port],
            true,
        )
    }
    #[inline]
    pub fn  mc_req_valid( &self, m: usize) -> bool
    {
        self._McReqValid[m]
    }
    #[inline]
    pub fn  mc_req_data( &self, m: usize) -> u64
    {
        self._McReqData[m]
    }
    #[inline]
    pub fn  mc_resp_ready( &self, m: usize) -> bool
    {
        self._McRespReady[m]
    }

    // Queue depths
    pub fn  QueueDepths( &self) -> KarstNocQueueDepths
    {
        KarstNocQueueDepths {
            _KlIngress: std::array::from_fn( |port| self._kl_rx_queue[port].Size()),
            _KlEgress: std::array::from_fn( |port| self._kl_tx_queue[port].Size()),
            _McRequest: std::array::from_fn( |mc| self._mc_req_queue[mc].Size()),
            _McResponse: std::array::from_fn( |mc| self._mc_resp_queue[mc].Size()),
        }
    }

    // Update outputs
    fn  update_outputs( &mut self)
    {
        USeg::FromLen( K_KL_PORTS_PER_HIND as u32).Traverse( |index| {
            let t   = index as usize;
            let     mut tx_valid = false;
            let     mut tx_data = 0u64;
            if !self._kl_tx_queue[t].IsEmpty() {
                tx_valid = true;
                tx_data = *self._kl_tx_queue[t].Front().unwrap();
            }
            self._last_kl_tx_presented[t] = tx_valid;
            self._KlRxReady[t] = !self._kl_rx_queue[t].IsFull();
            self._KlTxValid[t] = tx_valid;
            self._KlTxData[t] = tx_data;
        });
        USeg::FromLen( K_MC_PORTS_PER_HIND as u32).Traverse( |index| {
            let m   = index as usize;
            let     mut req_valid = false;
            let     mut req_data = 0u64;
            if !self._mc_req_queue[m].IsEmpty() {
                req_valid = true;
                req_data = *self._mc_req_queue[m].Front().unwrap();
            }
            self._last_mc_req_presented[m] = req_valid;
            self._McRespReady[m] = !self._mc_resp_queue[m].IsFull();
            self._McReqValid[m] = req_valid;
            self._McReqData[m] = req_data;
        });
    }

    // Execute one bounded step
    pub fn  step(
        &mut self, kl_rx_valid: &[bool; K_KL_PORTS_PER_HIND],
        kl_rx_data: &[u64; K_KL_PORTS_PER_HIND], kl_tx_ready: &[bool; K_KL_PORTS_PER_HIND],
        mc_req_ready: &[bool; K_MC_PORTS_PER_HIND], mc_resp_valid: &[bool; K_MC_PORTS_PER_HIND],
        mc_resp_data: &[u64; K_MC_PORTS_PER_HIND],
    )
    {
        // 1. Retire successfully transferred outputs
        USeg::FromLen( K_MC_PORTS_PER_HIND as u32).Traverse( |index| {
            let m   = index as usize;
            if self._last_mc_req_presented[m] && mc_req_ready[m] && !self._mc_req_queue[m].IsEmpty() {
                self._mc_req_queue[m].PopFront();
            }
        });
        USeg::FromLen( K_KL_PORTS_PER_HIND as u32).Traverse( |index| {
            let t   = index as usize;
            if self._last_kl_tx_presented[t] && kl_tx_ready[t] && !self._kl_tx_queue[t].IsEmpty() {
                self._kl_tx_queue[t].PopFront();
            }
        });
        // 2. Capture ingress independently before routing to shared queues
        USeg::FromLen( K_KL_PORTS_PER_HIND as u32).Traverse( |index| {
            let t   = index as usize;
            if kl_rx_valid[t] && self._KlRxReady[t] {
                self._kl_rx_queue[t].PushBack( kl_rx_data[t]);
            }
        });
        // 3. Capture MC responses independently before routing them to shared links
        USeg::FromLen( K_MC_PORTS_PER_HIND as u32).Traverse( |index| {
            let m   = index as usize;
            if mc_resp_valid[m] && self._McRespReady[m] {
                self._mc_resp_queue[m].PushBack( mc_resp_data[m]);
            }
        });
        // 4. Route buffered ingress to its selected output queue
        USeg::FromLen( K_KL_PORTS_PER_HIND as u32).Traverse( |index| {
            let t   = index as usize;
            if !self._kl_rx_queue[t].IsEmpty() {
                let     raw = *self._kl_rx_queue[t].Front().unwrap();
                let     flit = KarstFlit::Unpack( raw);
                let     target_die = ( flit._Addr >> K_DIE_ADDR_BIT) & 1;
                if target_die == self._die_id {
                    let     mc_idx = ( flit._Addr >> K_MC_ADDR_SHIFT) & K_MC_ADDR_MASK;
                    if !self._mc_req_queue[mc_idx as usize].IsFull() {
                        self._mc_req_queue[mc_idx as usize].PushBack( raw);
                        self._kl_rx_queue[t].PopFront();
                    }
                } else if !self._kl_tx_queue[K_INTERDIE_PORT_BASE].IsFull() {
                    self._kl_tx_queue[K_INTERDIE_PORT_BASE].PushBack( raw);
                    self._kl_rx_queue[t].PopFront();
                }
            }
        });
        USeg::FromLen( K_MC_PORTS_PER_HIND as u32).Traverse( |index| {
            let m   = index as usize;
            if !self._mc_resp_queue[m].IsEmpty() {
                let     raw = *self._mc_resp_queue[m].Front().unwrap();
                let     flit = KarstFlit::Unpack( raw);
                let     target_kl = if self._die_id == 0 {
                    ( flit._SrcId % ( K_HOSTS_PER_FABRIC as u8)) as usize
                } else if flit._SrcId >= ( K_HOSTS_PER_HIND as u8) {
                    ( ( flit._SrcId - ( K_HOSTS_PER_HIND as u8)) % ( K_HOSTS_PER_FABRIC as u8)) as usize
                } else {
                    ( ( flit._SrcId + ( K_HOSTS_PER_HIND as u8)) % ( K_HOSTS_PER_FABRIC as u8)) as usize
                };
                if target_kl < K_KL_PORTS_PER_HIND && !self._kl_tx_queue[target_kl].IsFull() {
                    self._kl_tx_queue[target_kl].PushBack( raw);
                    self._mc_resp_queue[m].PopFront();
                }
            }
        });
        // 5. Drive outputs for the next cycle
        self.update_outputs();
    }
}

//-------------------------------------------------------------------------------------------------
