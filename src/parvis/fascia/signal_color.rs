// signal_color.rs --------------------------------------------------------------------------------
//! Stable net identity colors shared by schematic routes, probe tiles and waveform lanes.

use iced::Color;

// Deterministic signal colors shared by schematics, probes, and waveform lanes.

/// Deterministic signal colors shared by schematics, probes, and waveform lanes.
pub fn SignalColorFor(name: &str, is_dark: bool) -> Color
{
    let mut hash = 2166136261u32;
    name.bytes().for_each(|byte| hash = (hash ^ u32::from(byte)).wrapping_mul(16777619));
    let hue = (hash % 360) as f32 / 60.0;
    let x = 0.76 * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (0.76, x, 0.0),
        1 => (x, 0.76, 0.0),
        2 => (0.0, 0.76, x),
        3 => (0.0, x, 0.76),
        4 => (x, 0.0, 0.76),
        _ => (0.76, 0.0, x),
    };
    if is_dark {
        return Color::from_rgb(r + 0.14, g + 0.14, b + 0.14);
    }
    return Color::from_rgb(r * 0.62 + 0.04, g * 0.62 + 0.04, b * 0.62 + 0.04);
}

// Signal color (dark-theme default)
pub fn SignalColor(name: &str) -> Color
{
    return SignalColorFor(name, true);
}

//-------------------------------------------------------------------------------------------------
