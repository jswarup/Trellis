//-- xplr.rs ---------------------------------------------------------------------------------------------------------
use crate::silo::Buff;

// Explorer metadata, leaf/branch/circuit contracts, streaming chunks, and child cursors.

//---------------------------------------------------------------------------------------------------------------------------------

/// Metadata record describing an explorer node's identity, label, and kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XplrNodeInfo
{
    _Id:        String,
    _Name:      String,
    _IsLeaf:    bool,
    _Provider:  String,
    _Size:      u64,
    _Extension: String,
}
impl XplrNodeInfo
{
    // Construct XplrNodeInfo
    pub fn New(id: String, name: String, isLeaf: bool, provider: String, size: u64,
               extension: String)
               -> Self
    {
        Self { _Id:        id,
               _Name:      name,
               _IsLeaf:    isLeaf,
               _Provider:  provider,
               _Size:      size,
               _Extension: extension, }
    }
    pub fn Id(&self) -> &str { &self._Id }
    pub fn Name(&self) -> &str { &self._Name }
    pub fn IsLeaf(&self) -> bool { self._IsLeaf }
    pub fn Provider(&self) -> &str { &self._Provider }
    pub fn Size(&self) -> u64 { self._Size }
    pub fn Extension(&self) -> &str { &self._Extension }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Chunk record returned while reading an explorer leaf's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamChunk
{
    _Path:      String,
    _Offset:    u64,
    _TotalSize: u64,
    _Content:   String,
}
impl StreamChunk
{
    // Construct StreamChunk
    pub fn New(path: String, offset: u64, totalSize: u64, content: String) -> Self
    {
        Self { _Path:      path,
               _Offset:    offset,
               _TotalSize: totalSize,
               _Content:   content, }
    }
    pub fn Path(&self) -> &str { &self._Path }
    pub fn Offset(&self) -> u64 { self._Offset }
    pub fn TotalSize(&self) -> u64 { self._TotalSize }
    pub fn Content(&self) -> &str { &self._Content }

    // Compute the geometric length
    pub fn Length(&self) -> u32 { self._Content.len() as u32 }
    pub fn IsEof(&self) -> bool { self._Offset + self._Content.len() as u64 >= self._TotalSize }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Common explorer-node contract for resource identity, metadata, and node capabilities.
pub trait Xplr
{
    fn Name(&self) -> &str;
    fn Path(&self) -> &str;
    fn IsLeaf(&self) -> bool { self.Leaf().is_some() }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { None }
    fn Branch(&self) -> Option<&dyn BranchXplr> { None }
    fn Circuit(&self) -> Option<&dyn CircuitXplr> { None }

    // Build fresco document
    fn BuildFrescoDocument(&self) -> Option<crate::fenst::fresco_document::FrescoDocument> { None }

    // Build geometry asset
    fn BuildGeometryAsset(&self) -> Option<crate::fenst::geometry::GeometryAsset> { None }
    fn AsAny(&self) -> Option<&dyn std::any::Any> { None }

    // Convert to info
    fn ToInfo(&self, provider: &str) -> XplrNodeInfo
    {
        let size = self.Leaf().map(|leaf| leaf.Size()).unwrap_or(0);
        let extension = self.Leaf()
                            .map(|leaf| leaf.Extension().to_string())
                            .unwrap_or_default();
        XplrNodeInfo::New(self.Path().to_string(),
                          self.Name().to_string(),
                          self.IsLeaf(),
                          provider.to_string(),
                          size,
                          extension)
    }

    // Traverse depth
    fn TraverseDepth<F>(&self, lambda: F)
        where Self: Sized,
              F: FnMut(&[&dyn Xplr], bool) -> bool
    {
        TraverseDepth(self, lambda);
    }
}
impl dyn Xplr + '_
{
    // Traverse depth
    pub fn TraverseDepth<F>(&self, lambda: F)
        where F: FnMut(&[&dyn Xplr], bool) -> bool
    {
        TraverseDepth(self, lambda);
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Explorer contract for reading or inspecting a leaf resource.
pub trait LeafXplr: Xplr
{
    fn Size(&self) -> u64;
    fn Extension(&self) -> &str;

    // Read a bounded chunk of leaf content
    fn ReadChunk(&self, offset: u64, length: u32) -> Result<StreamChunk, String>;
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Explorer contract for enumerating a resource's child nodes.
pub trait BranchXplr: Xplr
{
    // Load the branch's children as owned explorer nodes
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>;
    fn ChildCount(&self) -> Result<u32, String>;
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Signal direction for a hardware port or terminal pin.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum PortDirection
{
    #[default]
    In,
    Out,
    InOut,
}

/// The perimeter face of a module or boundary on which a pin/port is placed.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum PortSide
{
    #[default]
    West,
    East,
}

/// Description of a port / terminal pin on a hardware module boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortDescriptor
{
    pub name:      String,
    pub direction: PortDirection,
    pub width:     u32,
    pub type_name: String,
    pub side:      Option<PortSide>,
}
impl PortDescriptor
{
    // Construct PortDescriptor
    pub fn New(name: impl Into<String>, direction: PortDirection) -> Self
    {
        Self { name:      name.into(),
               direction,
               width:     1,
               type_name: String::new(),
               side:      None, }
    }

    // Construct with type
    pub fn WithType(mut self, width: u32, type_name: impl Into<String>) -> Self
    {
        self.width = width;
        self.type_name = type_name.into();
        self
    }

    // Construct with side
    pub fn WithSide(mut self, side: PortSide) -> Self
    {
        self.side = Some(side);
        self
    }
}

/// Description of an interconnect wire, net, or bus connection between ports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireDescriptor
{
    pub name:          String,
    pub driver_module: String,
    pub driver_port:   String,
    pub sink_module:   String,
    pub sink_port:     String,
    pub width:         u32,
    pub is_feedback:   bool,
}
impl WireDescriptor
{
    // Construct WireDescriptor
    pub fn New(
        driver_module: impl Into<String>,
        driver_port: impl Into<String>,
        sink_module: impl Into<String>,
        sink_port: impl Into<String>,
    ) -> Self
    {
        Self { name:          String::new(),
               driver_module: driver_module.into(),
               driver_port:   driver_port.into(),
               sink_module:   sink_module.into(),
               sink_port:     sink_port.into(),
               width:         1,
               is_feedback:   false, }
    }

    // Construct with name
    pub fn WithName(mut self, name: impl Into<String>) -> Self
    {
        self.name = name.into();
        self
    }

    // Construct with width
    pub fn WithWidth(mut self, width: u32) -> Self
    {
        self.width = width;
        self
    }

    // As feedback
    pub fn AsFeedback(mut self) -> Self
    {
        self.is_feedback = true;
        self
    }

    // Construct with feedback
    pub fn WithFeedback(mut self, is_feedback: bool) -> Self
    {
        self.is_feedback = is_feedback;
        self
    }
}

/// Circuit, hardware module, chiplet, or interconnect trait for Xplr entities.
///
/// Implemented by digital logic modules, SoC interconnect fabrics,
/// or any hardware block that can be inspected and laid out as a classical schematic with
/// perimeter input/output pins, internal submodules, and interconnecting wires/buses.
pub trait CircuitXplr: Xplr
{
    /// Functional type or kernel descriptor (e.g. "AND", "FullAdder", "HostNode", "NoC", "MemChan").
    fn ComponentType(&self) -> &str;

    /// Perimeter ports on this module boundary.
    fn Ports(&self) -> Vec<PortDescriptor>;

    /// Interconnecting wires / nets within this circuit level.
    fn Wires(&self) -> Vec<WireDescriptor>;

    /// Direct submodules / child components contained within this module.
    fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>;
}

/// Inspect a circuit beneath an already opened root using relative module names.
/// The callback borrows the matched module only for this inspection.
#[cfg(feature = "desktop")]
pub(crate) fn  WithCircuitAtPath<T>( root: &dyn CircuitXplr, path: &str,
                                   inspect: impl FnOnce( &dyn CircuitXplr) -> T) -> Option<T>
{
    if path.is_empty()
    {
        return Some(inspect(root));
    }
    let     (name, rest) = path.split_once('/').unwrap_or((path, ""));
    let     mut matches  = root.Submodules().into_iter().filter(|child| child.Name() == name);
    let     child        = matches.next()?;
    if matches.next().is_some()
    {
        return None;
    }
    return WithCircuitAtPath(child.as_ref(), rest, inspect);
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Maintains a traversal position while enumerating a branch's children.
struct ChildCursor
{
    _Children: Option<Buff<Box<dyn Xplr>>>,
    _Index:    u32,
}
impl ChildCursor
{
    // Construct ChildCursor
    fn New() -> Self
    {
        Self { _Children: None,
               _Index:    0, }
    }
    fn IsNull(&self) -> bool { self._Children.is_none() }
    fn Size(&self) -> u32
    {
        match &self._Children {
            Some(buff) => buff.Len().saturating_sub(self._Index),
            None => 0,
        }
    }
    fn CurrentChild(&self) -> Option<*const dyn Xplr>
    {
        match &self._Children {
            Some(buff) if self._Index < buff.Len() => {
                let node: &dyn Xplr = &*buff[self._Index];
                Some(node as *const dyn Xplr)
            }
            _ => None,
        }
    }

    // Advance the current execution state
    fn Advance(&mut self) { self._Index += 1; }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Iterative depth-first traversal over an `Xplr` tree.
///
/// - `lambda(ancestors, enter)` is called with the ancestor path slice `&[&dyn Xplr]` and `enter` flag.
/// - If `lambda` returns `false` on entry (`enter == true`), the node is treated as a leaf-node
///   (its children are not traversed and no exit call is made).
/// - If `lambda` returns `false` on exit (`enter == false`), the entire rewind process is aborted immediately.
pub fn TraverseDepth<F>(root: &dyn Xplr, lambda: F)
    where F: FnMut(&[&dyn Xplr], bool) -> bool
{
    let roots = [root];
    TraverseDepthRoots(&roots, lambda);
}

/// Iterative depth-first traversal over multiple root `Xplr` nodes.
pub fn TraverseDepthRoots<F>(roots: &[&dyn Xplr], mut lambda: F)
    where F: FnMut(&[&dyn Xplr], bool) -> bool
{
    let mut tokStk: Vec<*const dyn Xplr> = Vec::with_capacity(roots.len().max(16));
    let mut childStk: Vec<ChildCursor> = Vec::with_capacity(roots.len().max(16));
    let mut ancStk: Vec<*const dyn Xplr> = Vec::with_capacity(32);
    let mut ancRefs: Vec<&dyn Xplr> = Vec::with_capacity(32);

    for &root in roots.iter().rev() {
        tokStk.push(root as *const dyn Xplr);
        childStk.push(ChildCursor::New());
    }

    while let (Some(&tok), Some(childIter)) = (tokStk.last(), childStk.last_mut()) {
        let mut enterFlg = false;

        if childIter.IsNull() {
            // begin child traversal
            ancStk.push(tok);
            ancRefs.clear();
            for &ptr in &ancStk {
                // SAFETY: `ancStk` pointers borrow active nodes owned by ancestor `childIter` frames on this stack.
                ancRefs.push(unsafe { &*ptr });
            }
            enterFlg = true;
            let res = lambda(&ancRefs, enterFlg); // play the tag and declare that children are coming
            if res {
                // if lambda returns false, we do not traverse children
                // SAFETY: `tok` is the top active node in `ancStk` and remains alive for this frame.
                let node = unsafe { &*tok };
                if let Some(branch) = node.Branch() {
                    match branch.Children() {
                        Ok(children) => {
                            childIter._Children = Some(children);
                            childIter._Index = 0;
                        }
                        Err(_) => {
                            childIter._Children = Some(Buff::New());
                            childIter._Index = 0;
                        }
                    }
                } else {
                    childIter._Children = Some(Buff::New());
                    childIter._Index = 0;
                }
            } else {
                childIter._Children = Some(Buff::New());
                childIter._Index = 0;
            }
        }

        if childIter.Size() == 0 {
            // have no children left
            if !enterFlg {
                // No exit call, if it is a leaf
                ancRefs.clear();
                for &ptr in &ancStk {
                    // SAFETY: `ancStk` pointers borrow active nodes owned by ancestor `childIter` frames on this stack.
                    ancRefs.push(unsafe { &*ptr });
                }
                let res = lambda(&ancRefs, false); // exit call for the tag
                if !res {
                    // if lambda returns false on exit the entire rewind process is aborted
                    return;
                }
            }
            tokStk.pop();
            childStk.pop();
            let tk = ancStk.pop();
            debug_assert_eq!(tk, Some(tok));
            continue;
        }

        let nxChild = childIter.CurrentChild()
                               .expect("Valid child must exist when Size > 0");
        childIter.Advance();

        tokStk.push(nxChild);
        childStk.push(ChildCursor::New());
    }
}

//-------------------------------------------------------------------------------------------------
