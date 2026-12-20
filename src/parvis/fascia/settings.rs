// settings.rs ------------------------------------------------------------------------------------
//! Persistent workbench layout and theme preferences backed by a validated Flux record.

use crate::fascia::examples_workspace::ExamplesWorkspaceState;
use crate::fascia::theme::FasciaTheme;
use crate::flux::{FluxFile, FluxReadLimits, FluxValue};
use crate::silo::IArr;
use std::path::{Path, PathBuf};

// Persistent user preferences for Fascia theme, panel visibility, and splitter ratios.

//-------------------------------------------------------------------------------------------------

/// Validated workbench preferences persisted between sessions.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkbenchSettings
{
    pub theme:               FasciaTheme,
    pub show_sidebar:        bool,
    pub show_bottom_tray:    bool,
    pub show_properties:     bool,
    pub sidebar_width:       f32,
    pub properties_width:    f32,
    pub bottom_tray_height:  f32,
    pub circuit_split_ratio: f32,
}

impl Default for WorkbenchSettings
{
    // Construct the default WorkbenchSettings
    fn default() -> Self
    {
        return Self {
            theme:               FasciaTheme::default(),
            show_sidebar:        true,
            show_bottom_tray:    false,
            show_properties:     true,
            sidebar_width:       260.0,
            properties_width:    290.0,
            bottom_tray_height:  220.0,
            circuit_split_ratio: 0.50,
        };
    }
}

impl WorkbenchSettings
{
    // Clamp numerical layout fields into safe display bounds
    pub fn Normalized(mut self) -> Self
    {
        if !self.sidebar_width.is_finite() { self.sidebar_width = 260.0; }
        if !self.properties_width.is_finite() { self.properties_width = 290.0; }
        if !self.bottom_tray_height.is_finite() { self.bottom_tray_height = 220.0; }
        if !self.circuit_split_ratio.is_finite() { self.circuit_split_ratio = 0.50; }
        self.sidebar_width = self.sidebar_width.clamp(160.0, 520.0);
        self.properties_width = self.properties_width.clamp(200.0, 560.0);
        self.bottom_tray_height = self.bottom_tray_height.clamp(120.0, 520.0);
        self.circuit_split_ratio = self.circuit_split_ratio.clamp(0.20, 0.80);
        return self;
    }

    // Default persistence path in user local state
    pub fn DefaultPath() -> Option<PathBuf>
    {
        #[cfg(target_os = "windows")]
        let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("APPDATA"));
        #[cfg(not(target_os = "windows"))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").into_os_string()));
        return base.map(|root| PathBuf::from(root).join("Trellis").join("workbench_settings.tflx"));
    }

    // Convert into a typed FluxValue::Record
    pub fn ToFluxValue(&self) -> FluxValue
    {
        let s = self.clone().Normalized();
        return FluxValue::Record(crate::Buff![
            ("theme", FluxValue::String(ThemeToKey(s.theme).into())),
            ("show_sidebar", FluxValue::Bool(s.show_sidebar)),
            ("show_bottom_tray", FluxValue::Bool(s.show_bottom_tray)),
            ("show_properties", FluxValue::Bool(s.show_properties)),
            ("sidebar_width", FluxValue::F64(f64::from(s.sidebar_width))),
            ("properties_width", FluxValue::F64(f64::from(s.properties_width))),
            ("bottom_tray_height", FluxValue::F64(f64::from(s.bottom_tray_height))),
            ("circuit_split_ratio", FluxValue::F64(f64::from(s.circuit_split_ratio))),
        ]);
    }

    // Decode from a FluxValue::Record
    pub fn FromFluxValue(value: &FluxValue) -> Result<Self, String>
    {
        let FluxValue::Object(fields) = value else {
            return Err("WorkbenchSettings expected a Flux record".into());
        };
        let mut next = Self::default();
        fields.Arr().Traverse(|(k, v)| {
            match (k.as_str(), v) {
                ("theme", FluxValue::String(key)) => {
                    if let Ok(theme) = KeyToTheme(key.as_str()) { next.theme = theme; }
                }
                ("show_sidebar", FluxValue::Bool(b)) => next.show_sidebar = *b,
                ("show_bottom_tray", FluxValue::Bool(b)) => next.show_bottom_tray = *b,
                ("show_properties", FluxValue::Bool(b)) => next.show_properties = *b,
                ("sidebar_width", FluxValue::F64(n)) => next.sidebar_width = *n as f32,
                ("properties_width", FluxValue::F64(n)) => next.properties_width = *n as f32,
                ("bottom_tray_height", FluxValue::F64(n)) => next.bottom_tray_height = *n as f32,
                ("circuit_split_ratio", FluxValue::F64(n)) => next.circuit_split_ratio = *n as f32,
                _ => {}
            }
        });
        return Ok(next.Normalized());
    }

    // Load settings from a specific Flux file path
    pub fn LoadFrom(path: &Path) -> Result<Self, String>
    {
        let file = FluxFile::ReadWithLimits(path, FluxReadLimits::default())
            .map_err(|err| err.to_string())?;
        return Self::FromFluxValue(file.Payload());
    }

    // Save settings atomically to a specific Flux file path
    pub fn SaveTo(&self, path: &Path) -> Result<(), String>
    {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let file = FluxFile::New("trellis.fascia.settings", 1, self.ToFluxValue())
            .map_err(|err| err.to_string())?;
        file.Save(path).map_err(|err| err.to_string())?;
        return Ok(());
    }
}

// Map theme enum to stable Flux key
fn ThemeToKey(theme: FasciaTheme) -> &'static str
{
    return match theme {
        FasciaTheme::WindowsDark => "WindowsDark",
        FasciaTheme::WindowsLight => "WindowsLight",
        FasciaTheme::LinuxDark => "LinuxDark",
        FasciaTheme::LinuxLight => "LinuxLight",
        FasciaTheme::VsCodeDark => "VsCodeDark",
    };
}

// Map Flux key to theme enum
fn KeyToTheme(key: &str) -> Result<FasciaTheme, String>
{
    return match key {
        "WindowsDark" => Ok(FasciaTheme::WindowsDark),
        "WindowsLight" => Ok(FasciaTheme::WindowsLight),
        "LinuxDark" => Ok(FasciaTheme::LinuxDark),
        "LinuxLight" => Ok(FasciaTheme::LinuxLight),
        "VsCodeDark" => Ok(FasciaTheme::VsCodeDark),
        _ => Err(format!("Unknown theme key '{key}'")),
    };
}

// Apply split ratio to an examples workspace state if needed
pub fn ApplyCircuitSplit(ws: &mut ExamplesWorkspaceState, ratio: f32)
{
    ws.SetCircuitSplit(ratio);
}

//-------------------------------------------------------------------------------------------------
