// geometry.rs ------------------------------------------------------------------------------------
//! Explorer registry and presentation provider interfaces for geometry assets in `fenst`.
//! Core geometry domain structures are canonically defined in `atrium::fleck::geometry`.

pub use crate::fleck::geometry::*;
use std::sync::{OnceLock, RwLock};

// Geometry-loader contracts and registry adapters for explorer hosts.

//-------------------------------------------------------------------------------------------------
// Geometry Provider Trait & Registry

/// Trait implemented by file parsers / loaders (`fleck` for OBJ/PTS/E57) to produce `GeometryAsset`.
pub trait GeometryProvider: Send + Sync
{
    fn CanLoad(&self, extension: &str) -> bool;

    // Load from content
    fn LoadFromContent(&self, extension: &str, content: &str) -> Result<GeometryAsset, String>;

    // Load from path
    fn LoadFromPath(&self, path: &std::path::Path, _cancelled: &std::sync::atomic::AtomicBool) -> Result<GeometryAsset, String>
    {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        return self.LoadFromContent(ext, &content);
    }
}

/// Static registration record for a geometry-loading provider.
pub struct GeometryProviderRegistration(pub &'static dyn GeometryProvider);
inventory::collect!(GeometryProviderRegistration);

static GEOMETRY_PROVIDERS: OnceLock<RwLock<Vec<Box<dyn GeometryProvider>>>> = OnceLock::new();

// Geometry providers list
fn GeometryProvidersList() -> &'static RwLock<Vec<Box<dyn GeometryProvider>>>
{
    GEOMETRY_PROVIDERS.get_or_init(|| RwLock::new(Vec::new()))
}

/// Registers a geometry provider (e.g. from `fleck`).
pub fn RegisterGeometryProvider(provider: Box<dyn GeometryProvider>)
{
    let mut lock = GeometryProvidersList().write().unwrap();
    lock.push(provider);
}

/// Loads a geometry asset from content using registered geometry providers.
pub fn LoadGeometry(extension: &str, content: &str) -> Result<GeometryAsset, String>
{
    for reg in inventory::iter::<GeometryProviderRegistration>
    {
        if reg.0.CanLoad(extension)
        {
            return reg.0.LoadFromContent(extension, content);
        }
    }
    let lock = GeometryProvidersList().read().unwrap();
    for p in lock.iter()
    {
        if p.CanLoad(extension)
        {
            return p.LoadFromContent(extension, content);
        }
    }
    Err(format!("No geometry provider registered for format '{extension}'"))
}

/// Loads a geometry asset from a file path using registered geometry providers.
pub fn LoadGeometryFromPath(
    path:      &std::path::Path,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<GeometryAsset, String>
{
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    for reg in inventory::iter::<GeometryProviderRegistration>
    {
        if reg.0.CanLoad(extension)
        {
            return reg.0.LoadFromPath(path, cancelled);
        }
    }
    let lock = GeometryProvidersList().read().unwrap();
    for p in lock.iter()
    {
        if p.CanLoad(extension)
        {
            return p.LoadFromPath(path, cancelled);
        }
    }
    Err(format!("No geometry provider registered for format '{extension}'"))
}

//-------------------------------------------------------------------------------------------------
// Fleck Geometry Provider Registration

/// Stateless geometry provider dispatching OBJ, PTS, and E57 loads to Fleck.
pub struct FleckGeometryProvider;

impl GeometryProvider for FleckGeometryProvider
{
    fn CanLoad(&self, extension: &str) -> bool
    {
        extension.eq_ignore_ascii_case("obj")
            || extension.eq_ignore_ascii_case("pts")
            || extension.eq_ignore_ascii_case("e57")
    }

    // Load from content
    fn LoadFromContent(&self, extension: &str, content: &str) -> Result<GeometryAsset, String>
    {
        if extension.eq_ignore_ascii_case("pts") {
            let cloud = crate::fleck::ParsePts(content)?;
            crate::fleck::geometry::GeometryAssetFromPts(cloud)
        } else if extension.eq_ignore_ascii_case("obj") {
            let model = crate::fleck::ParseWaveObj(content)?;
            crate::fleck::geometry::GeometryAssetFromObj(model)
        } else if extension.eq_ignore_ascii_case("e57") {
            Err("E57 files are binary and must be loaded from a file path".to_string())
        } else {
            Err(format!("Unsupported extension for fleck geometry provider: {extension}"))
        }
    }

    // Load from path
    fn LoadFromPath(&self, path: &std::path::Path, cancelled: &std::sync::atomic::AtomicBool) -> Result<GeometryAsset, String>
    {
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if ext.eq_ignore_ascii_case("e57") {
            return crate::fleck::E57Reader::Open(path)?.IntoGeometry(4 * 1024 * 1024, cancelled);
        }
        if ext.eq_ignore_ascii_case( "pts") {
            let     file = std::fs::File::open( path).map_err( |error| error.to_string())?;
            let     cloud = crate::fleck::ptio::ReadPts( &mut std::io::BufReader::new( file), cancelled)?;
            if cancelled.load( std::sync::atomic::Ordering::Acquire) {
                return Err( "Loading cancelled.".into());
            }
            return GeometryAssetFromPts( cloud);
        }
        if ext.eq_ignore_ascii_case( "obj") {
            let     file = std::fs::File::open( path).map_err( |error| error.to_string())?;
            let     model = crate::fleck::waveobjio::ReadWaveObj( &mut std::io::BufReader::new( file), cancelled)?;
            if cancelled.load( std::sync::atomic::Ordering::Acquire) {
                return Err( "Loading cancelled.".into());
            }
            return GeometryAssetFromObj( model);
        }
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        return self.LoadFromContent(ext, &content);
    }
}

static FLECK_PROVIDER: FleckGeometryProvider = FleckGeometryProvider;

inventory::submit! {
    GeometryProviderRegistration(&FLECK_PROVIDER)
}

//-------------------------------------------------------------------------------------------------
