// config.rs -----------------------------------------------------------------------------------
// src/crew/config.rs
use crate::silo::buff::Buff;

// Passive routing configuration mapping source nodes to destination node IDs.

/// Routing record identifying a source node and the destination nodes that receive its bytes.
#[derive( Clone)]
pub struct CrewLinkConfig
{
    pub source_node_id: u32,
    pub destination_node_ids: Buff< u32>,
}

//-------------------------------------------------------------------------------------------------
