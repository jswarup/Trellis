// example.rs -----------------------------------------------------------------------------------------------------

use crate::cove::{TestContext, TestKind};
use crate::fenst::{BranchXplr, LeafXplr, StreamChunk, Xplr, XplrProvider};
use crate::silo::{Buff, Stash, USeg};

// Inspectable example artifacts, runnable example contracts, and explorer providers.

//-------------------------------------------------------------------------------------------------

/// Inspectable text/JSON leaf node for an example result.
#[derive( Clone)]
pub struct ExampleText
{
    _Name:      String,
    _Path:      String,
    _Extension: String,
    _Content:   String,
}

impl ExampleText
{
    // Construct ExampleText
    pub fn New(
        name: impl Into<String>,
        path: impl Into<String>,
        extension: impl Into<String>,
        content: impl Into<String>,
    ) -> Self
    {
        return Self {
            _Name:      name.into(),
            _Path:      path.into(),
            _Extension: extension.into(),
            _Content:   content.into(),
        };
    }
}

impl Xplr for ExampleText
{
    fn Name(&self) -> &str { &self._Name }
    fn Path(&self) -> &str { &self._Path }
    fn IsLeaf(&self) -> bool { true }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { Some(self) }
}

impl LeafXplr for ExampleText
{
    fn Size(&self) -> u64 { self._Content.len() as u64 }
    fn Extension(&self) -> &str { &self._Extension }

    // Read a bounded chunk of leaf content
    fn ReadChunk(&self, offset: u64, length: u32) -> Result<StreamChunk, String>
    {
        let total = self._Content.len() as u64;
        let start = offset.min(total) as usize;
        let end = self._Content.floor_char_boundary( start.saturating_add( length as usize).min( self._Content.len()));
        let content = self._Content.get( start..end)
            .ok_or_else( || "Read offset must be at a UTF-8 character boundary".to_string())?;
        return Ok(StreamChunk::New(
            self._Path.clone(),
            offset,
            total,
            content.to_string(),
        ));
    }
}

//-------------------------------------------------------------------------------------------------

/// Cloneable node inside an inspectable example tree.
#[derive(Clone)]
pub enum ExampleNode
{
    Leaf(ExampleText),
    Branch(ExampleBranch),
}

impl Xplr for ExampleNode
{
    fn Name(&self) -> &str
    {
        return match self {
            Self::Leaf(leaf) => leaf.Name(),
            Self::Branch(branch) => branch.Name(),
        };
    }

    fn Path(&self) -> &str
    {
        return match self {
            Self::Leaf(leaf) => leaf.Path(),
            Self::Branch(branch) => branch.Path(),
        };
    }

    fn IsLeaf(&self) -> bool { return matches!(self, Self::Leaf(_)); }

    fn Leaf(&self) -> Option<&dyn LeafXplr>
    {
        return match self {
            Self::Leaf(leaf) => Some(leaf),
            Self::Branch(_) => None,
        };
    }

    fn Branch(&self) -> Option<&dyn BranchXplr>
    {
        return match self {
            Self::Leaf(_) => None,
            Self::Branch(branch) => Some(branch),
        };
    }
}

/// Inspectable branch node grouping child `ExampleText` / `ExampleBranch` nodes.
#[derive(Clone)]
pub struct ExampleBranch
{
    _Name:     String,
    _Path:     String,
    _Children: Stash<ExampleNode>,
}

impl ExampleBranch
{
    // Construct ExampleBranch
    pub fn New(name: impl Into<String>, path: impl Into<String>) -> Self
    {
        return Self {
            _Name:     name.into(),
            _Path:     path.into(),
            _Children: Stash::New(),
        };
    }

    // Construct with leaf
    pub fn WithLeaf(
        mut self,
        name: impl Into<String>,
        path: impl Into<String>,
        extension: impl Into<String>,
        content: impl Into<String>,
    ) -> Self
    {
        self._Children.Push(ExampleNode::Leaf(ExampleText::New(name, path, extension, content)));
        return self;
    }

    // Construct with branch
    pub fn WithBranch(mut self, branch: ExampleBranch) -> Self
    {
        self._Children.Push(ExampleNode::Branch(branch));
        return self;
    }
}

impl Xplr for ExampleBranch
{
    fn Name(&self) -> &str { return &self._Name; }
    fn Path(&self) -> &str { return &self._Path; }
    fn IsLeaf(&self) -> bool { return false; }
    fn Branch(&self) -> Option<&dyn BranchXplr> { return Some(self); }
}

impl BranchXplr for ExampleBranch
{
    // Clone the stored example branches and leaves into explorer nodes
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let mut out = Stash::WithCapacity(self._Children.Size());
        USeg::FromLen(self._Children.Size()).Traverse(|i| {
            let child: Box<dyn Xplr> = match &self._Children[i] {
                ExampleNode::Leaf(leaf) => Box::new(leaf.clone()),
                ExampleNode::Branch(branch) => Box::new(branch.clone()),
            };
            out.Push(child);
        });
        return Ok(out.IntoBuff());
    }

    fn ChildCount(&self) -> Result<u32, String> { return Ok(self._Children.Size()); }
}

//-------------------------------------------------------------------------------------------------

/// Completed compute example with its validation record and an inspectable summary.
pub struct ExampleOperationReview
{
    _Summary: ExampleText,
    _Review:  crate::swarm::OperationReviewRecord,
}

impl ExampleOperationReview
{
    // Construct ExampleOperationReview
    pub fn  New(summary: ExampleText, review: crate::swarm::OperationReviewRecord) -> Self
    {
        return Self { _Summary: summary, _Review: review };
    }

    pub fn  Review(&self) -> &crate::swarm::OperationReviewRecord { return &self._Review; }

    pub fn  Summary(&self) -> &str { return &self._Summary._Content; }

    pub fn  MemoryMapSummary(&self) -> String
    {
        return format!(
            "{}\n```mermaid\n{}```",
            self._Review.RenderMemoryMapTable(),
            self._Review.RenderMemoryMapMermaid()
        );
    }
}

impl Xplr for ExampleOperationReview
{
    fn  Name(&self) -> &str { return self._Summary.Name(); }
    fn  Path(&self) -> &str { return self._Summary.Path(); }
    fn  Leaf(&self) -> Option<&dyn LeafXplr> { return Some(&self._Summary); }
    fn  AsAny(&self) -> Option<&dyn std::any::Any> { return Some(self); }
}

//-------------------------------------------------------------------------------------------------

pub type XplrExampleResult = Result<Box<dyn Xplr + Send>, String>;

/// An example registered with both Cove and the interactive explorer.
pub struct XplrExample
{
    pub suite: &'static str,
    pub name:  &'static str,
    pub func:  fn(&mut TestContext) -> XplrExampleResult,
}

inventory::collect!(XplrExample);

static REGISTERED_EXAMPLES: std::sync::OnceLock<Buff<&'static XplrExample>> =
    std::sync::OnceLock::new();

impl XplrExample
{
    // Enumerate registered example entries
    pub fn Registered() -> Buff<&'static Self>
    {
        return Self::RegisteredExamples().clone();
    }

    // Registered examples
    fn RegisteredExamples() -> &'static Buff<&'static Self>
    {
        return REGISTERED_EXAMPLES.get_or_init(|| {
                               let mut examples = Stash::New();
                               inventory::iter::<Self>.into_iter()
                                                      .for_each(|example| examples.Push(example));
                               examples.MutArr()
                                       .QSort(|a, b| (a.suite, a.name) < (b.suite, b.name));
                               examples.IntoBuff()
                           });
    }

    /// Resolves a catalog entry without executing it or opening a result.
    pub fn FindByUri(uri: &str) -> Option<&'static Self>
    {
        let (suite, name) = uri.strip_prefix("example://")?.split_once('/')?;
        let examples = Self::RegisteredExamples();
        let mut found = None;
        examples.USeg().Span(|index| {
            let example = examples[index];
            if example.suite == suite && example.name == name {
                found = Some(example);
                return false;
            }
            return true;
        });
        return found;
    }

    /// Assertions stay enabled in the UI. Failed runs never publish their root.
    pub fn Run(&self) -> XplrExampleResult
    {
        let mut ctx = TestContext::new(self.suite, self.name, TestKind::Example, 1, true, false);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                                  (self.func)(&mut ctx)
                                              })).map_err(|panic| {
                                                     let message =
                                                         panic.downcast_ref::<String>()
                                                              .map(String::as_str)
                                                              .or_else(|| {
                                                                  panic.downcast_ref::<&str>()
                                                                       .copied()
                                                              })
                                                              .unwrap_or("Unknown panic");
                                                     return format!("Example panicked: {message}");
                                                 })?;
        if ctx.fail_count != 0 {
            return Err(format!("{} assertion(s) failed", ctx.fail_count));
        }
        return result;
    }
}

impl Xplr for XplrExample
{
    fn Name(&self) -> &str { self.name }
    fn Path(&self) -> &str { self.name }
    fn IsLeaf(&self) -> bool { true }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { Some(self) }
}

impl LeafXplr for XplrExample
{
    fn Size(&self) -> u64 { (self.suite.len() + self.name.len() + 2) as u64 }
    fn Extension(&self) -> &str { "example" }

    // Read a bounded chunk of leaf content
    fn ReadChunk(&self, offset: u64, length: u32) -> Result<crate::fenst::StreamChunk, String>
    {
        let desc = format!("{}::{}", self.suite, self.name);
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(desc.len());
        let end = start.saturating_add(length as usize).min(desc.len());
        return Ok(crate::fenst::StreamChunk::New(
            self.name.to_string(),
            offset,
            self.Size(),
            desc[start..end].to_string(),
        ));
    }
}

//-------------------------------------------------------------------------------------------------
/// An Xplr node representing an individual test example under `example://<suite>/<name>`.
pub struct ExampleItemXplr
{
    _Suite:   String,
    _Name:    String,
    _Path:    String,
    _Example: &'static XplrExample,
    _Cached:  std::sync::OnceLock<Result<Box<dyn Xplr + Send>, String>>,
}

impl ExampleItemXplr
{
    // Construct ExampleItemXplr
    pub fn New(example: &'static XplrExample) -> Self
    {
        return Self {
            _Suite:   example.suite.to_string(),
            _Name:    example.name.to_string(),
            _Path:    format!("example://{}/{}", example.suite, example.name),
            _Example: example,
            _Cached:  std::sync::OnceLock::new(),
        };
    }

    pub fn Suite(&self) -> &str { &self._Suite }
    pub fn Example(&self) -> &'static XplrExample { self._Example }

    pub fn HasExecuted(&self) -> bool
    {
        return self._Cached.get().is_some();
    }

    // Ensure executed
    pub fn EnsureExecuted(&self) -> Result<&(dyn Xplr + Send), &str>
    {
        let res = self._Cached.get_or_init(|| self._Example.Run());
        match res {
            Ok(root) => Ok(root.as_ref()),
            Err(e) => Err(e.as_str()),
        }
    }

    // Build the example description with its latest cached run status
    pub fn Description(&self) -> String
    {
        let status = if let Some(res) = self._Cached.get() {
            if res.is_ok() { "Passed" } else { "Failed" }
        } else {
            "Ready to run"
        };
        return format!(
            "Example: {}::{}\nPath: {}\nStatus: {}\n",
            self._Suite, self._Name, self._Path, status
        );
    }
}

impl Xplr for ExampleItemXplr
{
    fn Name(&self) -> &str { &self._Name }
    fn Path(&self) -> &str { &self._Path }

    // Prior to explicit execution, an example item is presented as a runnable leaf in explorer trees.
    // After execution, it reflects whether the produced result is a branch or leaf.
    fn IsLeaf(&self) -> bool
    {
        if let Some(Ok(root)) = self._Cached.get() {
            return root.IsLeaf();
        }
        return true;
    }

    fn Leaf(&self) -> Option<&dyn LeafXplr>
    {
        if let Some(Ok(root)) = self._Cached.get()
            && root.IsLeaf()
        {
            return root.Leaf();
        }
        return Some(self);
    }

    fn Branch(&self) -> Option<&dyn BranchXplr>
    {
        return Some(self);
    }

    fn Circuit(&self) -> Option<&dyn crate::fenst::xplr::CircuitXplr>
    {
        return self.EnsureExecuted().ok()?.Circuit();
    }
}

impl LeafXplr for ExampleItemXplr
{
    fn Size(&self) -> u64 { self.Description().len() as u64 }
    fn Extension(&self) -> &str { "example" }

    // Read a bounded chunk of leaf content
    fn ReadChunk(&self, offset: u64, length: u32) -> Result<crate::fenst::StreamChunk, String>
    {
        let desc = self.Description();
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(desc.len());
        let end = start.saturating_add(length as usize).min(desc.len());
        return Ok(crate::fenst::StreamChunk::New(
            self._Path.clone(),
            offset,
            self.Size(),
            desc[start..end].to_string(),
        ));
    }
}

impl BranchXplr for ExampleItemXplr
{
    // Run the example and expose the result branch's children
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let res = self._Example.Run()?;
        if let Some(branch) = res.Branch() {
            let children = branch.Children()?;
            let mut stash = Stash::New();
            let parent_path = self._Path.clone();
            let (ptr, cap) = children.IntoRawParts();

            let decided = res.Circuit()
                             .map(crate::fenst::circuit_layout::DecideSubmodulePortSides);

            USeg::FromLen(cap).Traverse(|i| {
                                  // SAFETY: `i < cap` from `IntoRawParts()` so `ptr.add(i)` is initialized and moved once.
                                  let child: Box<dyn Xplr> =
                                      unsafe { std::ptr::read(ptr.add(i as usize)) };
                                  let child_path = if child.Path().starts_with("example://") {
                                      child.Path().to_string()
                                  } else {
                                      format!("{}/{}", parent_path, child.Name())
                                  };
                                  let mut child_sides = Vec::new();
                                  if let Some(d) = &decided {
                                      USeg::FromLen(d.len() as u32).Span(|dIdx| {
                                                                       let (name, sides) =
                                                                           &d[dIdx as usize];
                                                                       if name == child.Name() {
                                                                           child_sides =
                                                                               sides.clone();
                                                                           return false;
                                                                       }
                                                                       true
                                                                   });
                                  }
                                  stash.Push(Box::new(SubmoduleXplr::NewWithPortSides(child,
                                                                                      child_path,
                                                                                      child_sides))
                                             as Box<dyn Xplr>);
                              });
            if cap > 0 && !ptr.is_null() {
                let layout = std::alloc::Layout::array::<Box<dyn Xplr>>(cap as usize).unwrap();
                // SAFETY: all `cap` elements were moved out above and `ptr` was allocated by `Buff` with `layout`.
                unsafe {
                    std::alloc::dealloc(ptr as *mut u8, layout);
                }
            }
            return Ok(stash.IntoBuff());
        }
        let mut stash = Stash::New();
        stash.Push(res as Box<dyn Xplr>);
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String>
    {
        if let Some(Ok(root)) = self._Cached.get()
           && let Some(branch) = root.Branch()
        {
            return branch.ChildCount();
        }
        return Ok(0);
    }
}

//-------------------------------------------------------------------------------------------------
/// An Xplr node representing an individual submodule within a running example hierarchy.
pub struct SubmoduleXplr
{
    _Node:      Box<dyn Xplr>,
    _Path:      String,
    _PortSides: Vec<(String, crate::fenst::xplr::PortSide)>,
}

impl SubmoduleXplr
{
    // Construct SubmoduleXplr
    pub fn New(node: Box<dyn Xplr>, path: String) -> Self
    {
        Self::NewWithPortSides(node, path, Vec::new())
    }

    // Construct with port sides
    pub fn NewWithPortSides(node: Box<dyn Xplr>, path: String,
                            portSides: Vec<(String, crate::fenst::xplr::PortSide)>)
                            -> Self
    {
        Self { _Node:      node,
               _Path:      path,
               _PortSides: portSides, }
    }
}

impl Xplr for SubmoduleXplr
{
    fn Name(&self) -> &str { self._Node.Name() }
    fn Path(&self) -> &str
    {
        if self._Node.Path().starts_with("example://") {
            self._Node.Path()
        } else {
            &self._Path
        }
    }
    fn IsLeaf(&self) -> bool { self._Node.IsLeaf() }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { self._Node.Leaf() }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
    fn Circuit(&self) -> Option<&dyn crate::fenst::xplr::CircuitXplr>
    {
        if self._Node.Circuit().is_some() {
            Some(self)
        } else {
            None
        }
    }
}

impl crate::fenst::xplr::CircuitXplr for SubmoduleXplr
{
    fn ComponentType(&self) -> &str
    {
        self._Node
            .Circuit()
            .map(|c| c.ComponentType())
            .unwrap_or("")
    }

    // Copy the wrapped circuit's ports and apply the configured side overrides
    fn Ports(&self) -> Vec<crate::fenst::xplr::PortDescriptor>
    {
        let Some(c) = self._Node.Circuit() else {
            return Vec::new();
        };
        let mut ports = c.Ports();
        if !self._PortSides.is_empty() {
            USeg::FromLen(ports.len() as u32).Traverse(|i| {
                let p = &mut ports[i as usize];
                USeg::FromLen(self._PortSides.len() as u32).Span(|sIdx| {
                                                               let (name, side) =
                                                                   &self._PortSides[sIdx as usize];
                                                               if p.name == *name {
                                                                   p.side = Some(*side);
                                                                   return false;
                                                               }
                                                               true
                                                           });
            });
        }
        ports
    }

    fn Wires(&self) -> Vec<crate::fenst::xplr::WireDescriptor>
    {
        self._Node.Circuit().map(|c| c.Wires()).unwrap_or_default()
    }

    // Obtain submodules from the example result's wrapped circuit explorer
    fn Submodules(&self) -> Vec<Box<dyn crate::fenst::xplr::CircuitXplr + '_>>
    {
        self._Node
            .Circuit()
            .map(|c| c.Submodules())
            .unwrap_or_default()
    }
}

impl BranchXplr for SubmoduleXplr
{
    // Build child result explorers with their parent resource path
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        if let Some(branch) = self._Node.Branch() {
            let children = branch.Children()?;
            let mut stash = Stash::New();
            let parent_path = self.Path().to_string();
            let (ptr, cap) = children.IntoRawParts();

            let decided = self.Circuit()
                              .map(crate::fenst::circuit_layout::DecideSubmodulePortSides);

            USeg::FromLen(cap).Traverse(|i| {
                                  // SAFETY: `i < cap` from `IntoRawParts()` so `ptr.add(i)` is initialized and moved once.
                                  let child: Box<dyn Xplr> =
                                      unsafe { std::ptr::read(ptr.add(i as usize)) };
                                  let child_path = if child.Path().starts_with("example://") {
                                      child.Path().to_string()
                                  } else {
                                      format!("{}/{}", parent_path, child.Name())
                                  };
                                  let mut child_sides = Vec::new();
                                  if let Some(d) = &decided {
                                      USeg::FromLen(d.len() as u32).Span(|dIdx| {
                                                                       let (name, sides) =
                                                                           &d[dIdx as usize];
                                                                       if name == child.Name() {
                                                                           child_sides =
                                                                               sides.clone();
                                                                           return false;
                                                                       }
                                                                       true
                                                                   });
                                  }
                                  stash.Push(Box::new(SubmoduleXplr::NewWithPortSides(child,
                                                                                      child_path,
                                                                                      child_sides))
                                             as Box<dyn Xplr>);
                              });
            if cap > 0 && !ptr.is_null() {
                let layout = std::alloc::Layout::array::<Box<dyn Xplr>>(cap as usize).unwrap();
                // SAFETY: all `cap` elements were moved out above and `ptr` was allocated by `Buff` with `layout`.
                unsafe {
                    std::alloc::dealloc(ptr as *mut u8, layout);
                }
            }
            return Ok(stash.IntoBuff());
        }
        Ok(Buff::New())
    }

    fn ChildCount(&self) -> Result<u32, String>
    {
        if let Some(branch) = self._Node.Branch() {
            return branch.ChildCount();
        }
        Ok(0)
    }
}

//-------------------------------------------------------------------------------------------------
/// An Xplr branch representing an entire test suite under `example://<suite>`.
pub struct ExampleSuiteXplr
{
    _Name:     String,
    _Path:     String,
    _Examples: Buff<&'static XplrExample>,
}

impl ExampleSuiteXplr
{
    // Construct ExampleSuiteXplr
    pub fn New(suite: &str) -> Self
    {
        let all = XplrExample::Registered();
        let mut matching = Stash::New();
        all.Traverse(|ex| {
               if ex.suite == suite {
                   matching.Push(*ex);
               }
           });
        Self { _Name:     suite.to_string(),
               _Path:     format!("example://{}", suite),
               _Examples: matching.IntoBuff(), }
    }
}

impl Xplr for ExampleSuiteXplr
{
    fn Name(&self) -> &str { &self._Name }
    fn Path(&self) -> &str { &self._Path }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
}

impl BranchXplr for ExampleSuiteXplr
{
    // Build one explorer node for each example in the suite
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let mut stash = Stash::New();
        self._Examples.Traverse(|ex| {
                          stash.Push(Box::new(ExampleItemXplr::New(ex)) as Box<dyn Xplr>);
                      });
        if self._Name == "Fresco" {
            stash.Push(Box::new(FrescoExampleLink) as Box<dyn Xplr>);
        }
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String>
    {
        return Ok(self._Examples.Len() + u32::from(self._Name == "Fresco"));
    }
}

//-------------------------------------------------------------------------------------------------
/// Links an example artifact to the formula document it can open.
struct FrescoExampleLink;

impl Xplr for FrescoExampleLink
{
    fn Name(&self) -> &str { crate::fenst::fresco_resource::FRESCO_EXAMPLE_TITLE }
    fn Path(&self) -> &str { crate::fenst::fresco_resource::FRESCO_EXAMPLE_URI }
    fn IsLeaf(&self) -> bool { true }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { Some(self) }
}

impl LeafXplr for FrescoExampleLink
{
    fn Size(&self) -> u64 { crate::fenst::fresco_resource::FRESCO_EXAMPLE_DESCRIPTION.len() as u64 }
    fn Extension(&self) -> &str { "example" }

    // Read a bounded chunk of leaf content
    fn ReadChunk(&self, offset: u64, length: u32) -> Result<crate::fenst::StreamChunk, String>
    {
        let desc = crate::fenst::fresco_resource::FRESCO_EXAMPLE_DESCRIPTION;
        let start = offset.min(self.Size()) as usize;
        let end = start.saturating_add(length as usize).min(desc.len());
        return Ok(crate::fenst::StreamChunk::New(self.Path().to_string(), offset, self.Size(),
                                                 desc[start..end].to_string()));
    }
}

//-------------------------------------------------------------------------------------------------
/// The root Xplr branch representing all registered examples under `example://`.
pub struct ExamplesRootXplr
{
    _Path: String,
}

impl ExamplesRootXplr
{
    // Construct ExamplesRootXplr
    pub fn New() -> Self { Self { _Path: "example://".to_string(), } }

    // Collect the registered example suites
    pub fn Suites() -> Buff<String>
    {
        let all = XplrExample::Registered();
        let mut suites = Stash::New();
        let mut last = "";
        let mut hasFresco = false;
        all.Traverse(|ex| {
               if ex.suite != last {
                   last = ex.suite;
                   hasFresco |= last == "Fresco";
                   suites.Push(ex.suite.to_string());
               }
           });
        if !hasFresco {
            suites.Push("Fresco".to_string());
        }
        suites.IntoBuff()
    }
}

impl Default for ExamplesRootXplr
{
    // Construct the default ExamplesRootXplr
    fn default() -> Self { Self::New() }
}

impl Xplr for ExamplesRootXplr
{
    fn Name(&self) -> &str { "Examples" }
    fn Path(&self) -> &str { &self._Path }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
}

impl BranchXplr for ExamplesRootXplr
{
    // Build suite explorers for the examples root
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let suites = Self::Suites();
        let mut stash = Stash::New();
        suites.Traverse(|s| {
                  stash.Push(Box::new(ExampleSuiteXplr::New(s)) as Box<dyn Xplr>);
              });
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String> { Ok(Self::Suites().Len()) }
}

//-------------------------------------------------------------------------------------------------
/// Example provider resolving `example://` URIs.
pub struct ExampleProvider;

impl ExampleProvider
{
    // Construct ExampleProvider
    pub fn New() -> Self { Self }
}

impl Default for ExampleProvider
{
    // Construct the default ExampleProvider
    fn default() -> Self { Self::New() }
}

impl XplrProvider for ExampleProvider
{
    fn Scheme(&self) -> &str { "example" }

    // Open root
    fn OpenRoot(&self, uri: &str) -> Result<Box<dyn BranchXplr>, String>
    {
        let stripped = uri.strip_prefix("example://").unwrap_or(uri);
        let trimmed = stripped.trim_matches('/');
        if trimmed.is_empty() {
            return Ok(Box::new(ExamplesRootXplr::New()));
        }
        let Some((suite, rest)) = trimmed.split_once('/') else {
            return Ok(Box::new(ExampleSuiteXplr::New(trimmed)));
        };

        let (example_name, sub_path) = match rest.split_once('/') {
            Some((ex_name, sub)) => (ex_name, Some(sub)),
            None => (rest, None),
        };

        let isDadda = suite == "Rube" && example_name == "DaddaMultiplier4x4";
        if isDadda && sub_path.is_none() {
            return Ok(Box::new(crate::fenst::rube_resource::OpenDaddaSchematic()));
        }
        let all = XplrExample::Registered();
        let mut found = None;
        all.Traverse(|ex| {
               if ex.suite == suite && ex.name == example_name {
                   found = Some(*ex);
               }
           });

        let Some(ex) = found else {
            return Err(format!("Example not found: {}/{}", suite, example_name));
        };

        if sub_path.is_none() {
            return Ok(Box::new(ExampleItemXplr::New(ex)));
        }

        let sub = sub_path.unwrap();
        let mut current_node: Box<dyn Xplr> = if isDadda {
            Box::new(crate::fenst::rube_resource::OpenDaddaSchematic())
        } else {
            ex.Run()?
        };
        let mut current_path = format!("example://{}/{}", suite, example_name);
        let mut current_sides: Vec<(String, crate::fenst::xplr::PortSide)> = Vec::new();

        for seg in sub.split('/') {
            if seg.is_empty() {
                continue;
            }
            let branch = current_node.Branch().ok_or_else(|| {
                format!("Node '{}' is a leaf and cannot navigate into '{}'", current_node.Name(), seg)
            })?;
            let children = branch.Children()?;
            let mut matched_idx = u32::MAX;
            children.USeg().Span(|idx| {
                               let child = &children[idx];
                               if child.Name().eq_ignore_ascii_case(seg)
                                  || child.Path().ends_with(seg)
                                  || child.Name()
                                          .replace(' ', "")
                                          .eq_ignore_ascii_case(&seg.replace(' ', ""))
                               {
                                   matched_idx = idx;
                                   return false;
                               }
                               true
                           });

            if matched_idx == u32::MAX {
                return Err(format!("Submodule '{}' not found in '{}'",
                                   seg,
                                   current_node.Name()));
            }

            let decided = current_node.Circuit()
                                      .map(crate::fenst::circuit_layout::DecideSubmodulePortSides);
            let child = children.ExtractAt(matched_idx);
            let mut child_sides = Vec::new();
            if let Some(d) = &decided {
                USeg::FromLen(d.len() as u32).Span(|dIdx| {
                                                 let (name, sides) = &d[dIdx as usize];
                                                 if name == child.Name() {
                                                     child_sides = sides.clone();
                                                     return false;
                                                 }
                                                 true
                                             });
            }
            current_sides = child_sides;
            current_node = child;
            current_path = format!("{}/{}", current_path, seg);
        }

        Ok(Box::new(SubmoduleXplr::NewWithPortSides(current_node,
                                                    current_path,
                                                    current_sides)))
    }
}

//-------------------------------------------------------------------------------------------------
