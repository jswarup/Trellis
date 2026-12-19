// fresco_resource.rs ------------------------------------------------------------------------------
//! Opening and inspecting Fresco examples across workbench hosts.

use crate::fenst::example::XplrExample;
pub use crate::fenst::example::ExampleText as FrescoTextLeaf;
use crate::fenst::fresco_document::FrescoDocument;
use crate::fenst::xplr::{BranchXplr, Xplr};
use crate::silo::{Buff, Stash};

// Fresco example resources combining formula documents with inspectable artifacts.

//-------------------------------------------------------------------------------------------------

pub const FRESCO_EXAMPLE_URI: &str = "example://Fresco/MathView";
pub const FRESCO_PLOTTING_URI: &str = "example://Fresco/FunctionPlotting2dAnd3d";
pub const FRESCO_EXAMPLE_TITLE: &str = "Math View";
pub const FRESCO_EXAMPLE_DESCRIPTION: &str = "Inspect symbolic scalar, vector, and matrix expressions.";

//-------------------------------------------------------------------------------------------------

/// `Xplr` branch returned by `Fresco` `XplrExample`s, bundling a `FrescoDocument` builder
/// for `MathView` alongside inspectable text/JSON artifact leaves.
pub struct FrescoExampleXplr
{
    _Title:       String,
    _Uri:         String,
    _Description: String,
    _Builder:     fn() -> Result<FrescoDocument, String>,
    _Artifacts:   Vec<FrescoTextLeaf>,
}

impl FrescoExampleXplr
{
    // Construct FrescoExampleXplr
    pub fn New(
        title: impl Into<String>,
        uri: impl Into<String>,
        description: impl Into<String>,
        root_count: u32,
        builder: fn() -> Result<FrescoDocument, String>,
        artifacts: Vec<FrescoTextLeaf>,
    ) -> Self
    {
        let title_str = title.into();
        let uri_str = uri.into();
        let desc_str = description.into();
        let mut all_artifacts = Vec::with_capacity(artifacts.len() + 1);
        all_artifacts.push(FrescoTextLeaf::New(
            "Overview.txt",
            format!("{}/Overview.txt", uri_str),
            "txt",
            format!("{}\nURI: {}\nRoots: {}\n{}", title_str, uri_str, root_count, desc_str),
        ));
        all_artifacts.extend(artifacts);
        return Self {
            _Title:       title_str,
            _Uri:         uri_str,
            _Description: desc_str,
            _Builder:     builder,
            _Artifacts:   all_artifacts,
        };
    }

    pub fn Description(&self) -> &str { &self._Description }
}

impl Xplr for FrescoExampleXplr
{
    fn Name(&self) -> &str { &self._Title }
    fn Path(&self) -> &str { &self._Uri }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }

    // Build fresco document
    fn BuildFrescoDocument(&self) -> Option<FrescoDocument> { (self._Builder)().ok() }
}

impl BranchXplr for FrescoExampleXplr
{
    fn ChildCount(&self) -> Result<u32, String> { Ok(self._Artifacts.len() as u32) }

    // Clone the stored artifact leaves into owned explorer nodes
    fn Children(&self) -> Result<Buff<Box<dyn Xplr>>, String>
    {
        let mut out = Stash::<Box<dyn Xplr>>::WithCapacity(self._Artifacts.len() as u32);
        for leaf in &self._Artifacts {
            out.Push(Box::new(leaf.clone()));
        }
        return Ok(out.IntoBuff());
    }
}

//-------------------------------------------------------------------------------------------------

/// Opens the built-in `FRESCO_EXAMPLE_URI` or executes a registered `example://Fresco/*`
/// `XplrExample` and builds its `FrescoDocument`.
pub fn OpenFrescoExample(uri: &str) -> Option<FrescoDocument>
{
    if uri == FRESCO_EXAMPLE_URI {
        return Some(FrescoDocument::CreateExample());
    }
    let uri = match uri {
        "example://Fresco/Plot2dCurves" | "example://Fresco/Plot3dSurface" => FRESCO_PLOTTING_URI,
        _ => uri,
    };
    if uri.starts_with("example://Fresco/")
        && let Some(example) = XplrExample::FindByUri(uri)
        && let Ok(root) = example.Run()
    {
        return root.BuildFrescoDocument();
    }
    return None;
}

//-------------------------------------------------------------------------------------------------
