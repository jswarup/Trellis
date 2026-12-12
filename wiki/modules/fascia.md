# Fascia: Desktop Shell, Interactive Workbench & Visualization

## Follow a click through the workbench

When you open a sketch, the window needs to remember which tab is active, turn pointer movement into editing actions, and draw the result. Fascia connects those parts. If you use the wheel to zoom, the view changes. If you edit a circle’s radius, the document changes and the view needs to show the new shape.

You can see the distinction yourself. Launch `cargo run -- --ui`, choose **New Sketch**, choose **Circle**, and draw one. Zoom the canvas and inspect the circle’s radius in the properties panel. Read the sketch canvas section with that interaction in mind, then follow the document model into [Fenst](fenst.md).

### Follow one edit from the pointer to the document

When you place the circle, the pointer gives the canvas a location on the screen. The view uses its current zoom and pan to find the corresponding point in the sketch. The drawing tool interprets the first click as the center and the second as a point on the circumference. That gives the document two meaningful values to store, a center and a radius.

Switch to **Select** and edit the radius through **Apply changes** in the properties panel. The edit updates the sketch data. As the workbench redraws, it uses the updated radius and the existing view settings. If you open a second sketch, it has its own document and view state. This is why it helps to ask which tab owns the state whenever you read an action handler. [First sketch walkthrough](../README.md#put-something-on-screen) · [Sketch canvas](../../src/parvis/fascia/sketch_canvas.rs) · [Sketch view](../../src/parvis/fascia/sketch_view.rs)

The evolution roadmap starts with recording a Dadda simulation and following its result through the schematic, waveform, Properties, and Output. It gives the delivery order and checks for the supporting workbench and framework changes. [Workbench and simulation evolution roadmap](../plans/remaining-implementation-roadmap.md)

### Inspect a Full Adder run

In Explorer, open **Examples > Rube > FullAdderExample**, or press **Ctrl+P** and search for **Full adder**. Choose **Run example** or press **Ctrl+R**. In the schematic, select an input pin to highlight its connected wire and read its direction in **Properties**. Select a module and choose **Inspect module** to see its internal connections. The up and down arrows select modules, the left and right arrows select pins, Enter opens a selected module, and Backspace returns to the previous level.

Open **Output** with **Ctrl+Shift+U** and use **Open Result** on the completed job. You can also find the result by its run number in Quick Open. Both paths restore the same run and schematic level. The result tree owns the circuit, and the schematic borrows it whenever you change levels. [Examples workflow roadmap](../plans/remaining-implementation-roadmap.md#simplify-examples-and-workbench-chrome)

### Record a Dadda multiplication

Open **Examples > Rube > DaddaMultiplier4x4** in Explorer and choose **Run example** to open the circuit. Choose **Record waveform**, then select **3 × 5 = 15** above the waveform. The active cursor moves to the cycle where the simulated output settled. Select **Schematic** and click `p0`, the lowest output bit. **Properties** shows `1` at that cycle because `15` in binary ends in `1`.

Open **Output** and choose **Open Result** on the recording job. You can also search for its recording number in **Quick Open**. Both routes open the original trace in the example run that requested it. If you stop a recording, you can still inspect the circuit and reopen earlier recordings. [Dadda fixture](../../src/parvis/fenst/rube_resource.rs) · [Recording workflow test](../../src/parvis/fascia/_tests.rs)

**Path:** [`src/parvis/fascia/`](../../src/parvis/fascia/)\
**Crate Member:** `trellis::fascia`  
**Status:** Desktop GUI & Visualization Subsystem

---

## 1. Module Overview & Mission

`fascia` is Trellis's native desktop application shell and interactive graphical workbench, built with the Iced GUI toolkit and WGPU. It provides:
- **Interactive EDA Schematic View (`cask_view.rs`)**: 2D schematic capture visualization with live signal probing (`LogicLevel`), real-time wire coloring, pin state badges, and hierarchical breadcrumb push/pop navigation.
- **Advanced Digital Waveform Viewer (`waveform.rs`)**: High-performance multi-signal timeline viewer with digital bus expansion, hexagonal transition diamonds, multi-radix value formatting (Hex, Dec, Bin, Ascii), and dual measurement cursors (Marker A, Marker B, $\Delta T$, frequency).
- **Parametric 2D CAD Sketch Canvas (`sketch_canvas.rs`)**: Interactive drafting canvas with sorted cache buffers (`Buff<CurveCacheEntry>`), durable dimension hit-testing, entity picking, and zero `RefCell`/`HashMap` structures.
- **In-Process Python Console (`python_console.rs`)**: Interactive REPL tab evaluating scripts against active circuits and CAD documents with asynchronous background worker threads.
- **Hardware-Accelerated 3D Viewport (`geometry_view.rs`)**: Orbit-camera controlled 3D viewport rendering meshes and LiDAR point clouds.

### Design Principles
- **Model-View-Update (MVU) Architecture**: Pure Elm/Iced architectural pattern isolating state mutations inside `update()` messages.
- **Zero-Allocation Cache Buffers**: Transient caches (like curve rendering tessellations) use pre-sorted `USeg Buff` collections rather than heap-allocating hash maps or interior mutability (`RefCell`).
- **Asynchronous Task Offloading**: Heavy file loading, constraint solving, and script executions are dispatched off the GUI thread to `heist` worker threads.
- **Strict Theme Adherence**: Every widget, wire, pin badge, and text label adheres dynamically to `FasciaTheme` palettes (`WindowsDark`, `WindowsLight`, `Gruvbox`).

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph ApplicationShell
        App[app.rs: AppState & run_app]
        Documents[document.rs: TabDocument & DocumentStore]
        Shell[shell.rs: view_shell]
        Theme[theme.rs: FasciaTheme & Palette]
        Tabs[tabs.rs: TabManager & TabItem]
    end
    subgraph InteractiveViews
        CaskView[cask_view.rs: Live Schematic Probing & Breadcrumbs]
        WaveformView[waveform.rs: Bus Expansion & Dual Cursors]
        SketchView[sketch_view.rs & sketch_canvas.rs: 2D CAD Canvas]
        GeoView[geometry_view.rs: 3D Viewport & OrbitCamera]
        PyConsole[python_console.rs: Embedded REPL Console]
    end
    subgraph UIChrome
        MenuBar[menubar.rs: view_menubar]
        ToolBar[toolbar.rs: view_toolbar]
        ActBar[activity_bar.rs: ActivityTab]
        Explorer[explorer.rs: FileTreeNode]
        StatusBar[status_bar.rs: StatusBarInfo]
    end

    App --> Shell
    App --> Documents
    Shell --> MenuBar
    Shell --> ToolBar
    Shell --> ActBar
    Shell --> Explorer
    Shell --> Tabs
    Shell --> StatusBar
    Documents --> CaskView
    Documents --> WaveformView
    Documents --> SketchView
    Documents --> GeoView
    Documents --> PyConsole
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `app.rs` | `AppState`, `AppMessage`, `run_app` | Top-level Iced application root, event routing, and window initialization. |
| `document.rs` | `TabDocument`, `IWorkbenchDocument`, `EditorDocument`, `DocumentStore` | Owns tab payloads, typed lookup, dirty state, close policy, and job cancellation. |
| `shell.rs` | `view_shell` | Assembles the complete desktop layout: top menus, side drawer, tab bar, document canvas, status bar. |
| `theme.rs` | `FasciaTheme`, `ThemePalette`, `FasciaStyle` | Theme definitions (`WindowsDark`, `WindowsLight`, `LinuxDark`, `LinuxLight`, `VsCodeDark`), colors, fonts, and widget styling rules. |
| `tabs.rs` | `TabManager`, `TabItem`, `TabKind`, `TabId` | Multi-document tab management (closing, switching, dirty indicators, tab kinds). |
| `cask_view.rs` | `CaskRenderer`, `Cask2dViewerState`, `SchematicProbeState`, `BreadcrumbSegment`, `LogicLevel` | Interactive EDA schematic canvas: live signal probing, pin/wire selection, and breadcrumb drill-down. |
| `waveform.rs` | `WaveformState`, `WaveformAction`, `view_waveform` | Digital waveform timeline viewer: bus expansion, hex diamonds, radix display, and dual measurement cursors (`CursorMarker`). |
| `sketch_canvas.rs`| `SketchCanvasState`, `SketchCanvasProgram`, `CurveCacheEntry` | 2D CAD sketch canvas using sorted `USeg` `Buff<CurveCacheEntry>` cache without `RefCell` or `HashMap`. |
| `sketch_tool.rs` | `SketchToolController`, `SketchToolKind`, `DraftGeometry` | Interactive headless drafting controller: Select, Line, Polyline, Circle, Arc, Ellipse, Fillet, Chamfer, Dimension, Move. |
| `sketch_view.rs` | `SketchViewerState`, `SketchViewAction`, `view_sketch_tab` | View adapter binding sketch document, history, toolbar, inspector, and canvas together. |
| `python_console.rs`| `PythonConsoleState`, `ConsoleHistoryItem`, `ConsoleExecutionResult` | In-process Python REPL tab with interactive code editor, output history, and background execution. |
| `geometry_view.rs`| `GeometryViewerState`, `GeometryAction`, `PointColor`, `ViewGeometry` | Iced `shader::Program` adapter binding `wgpu` device/queue into `swarm::viewport`. |
| `camera.rs` | `ViewCamera` | Spherical orbit camera calculations (orbit, pan, zoom, perspective/orthographic toggle). |
| `explorer.rs` | `ExplorerState`, `FileTreeNode`, `ExplorerTab`, `view_explorer*` | Interactive filesystem/examples/settings tree views with `Filter tree...` integrated with `fenst`. |
| `menubar.rs` | `view_menubar`, `MenuAction` | Dropdown menus integrated with `CommandRegistry`. |
| `toolbar.rs` | `view_toolbar`, `view_contextual_toolbar`, `ToolBarAction`, `ActiveToolContext` | Contextual action bar buttons integrated with `CommandRegistry`. |
| `activity_bar.rs`| `view_activity_bar`, `ActivityTab` | Leftmost icon bar switching sidebar modes (`Explorer`, `Examples`, `Search`, `Settings`). |
| `status_bar.rs` | `view_status_bar`, `StatusBarInfo` | Bottom footer showing active file, cursor position, encoding/indent, and status messages. |
| `command.rs`, `popups.rs`, `properties.rs`, `output.rs`, `heist_bridge.rs`, `examples_workspace.rs`, `math_view.rs`, `plot2d.rs`, `plot3d.rs`, `icons.rs` | `CommandRegistry`, `PopupState`, `PropertiesState`, `OutputStore`, `HeistUiRuntime`, `ExamplesWorkspaceState`, `FrescoViewerState`, `Plot2dState`, `ViewIcon` | Command/shortcut dispatch, Quick Open & Command Palette, Properties inspector, Job output & Heist worker runtime, Examples gallery, Math/2D/3D viewers, and vector canvas icons. |

---

## 3. Core Data Structures & Types

### 3.1 Live Signal Probing & Breadcrumbs (`cask_view.rs`)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicLevel {
    Unknown,
    Zero,
    One,
    HighZ,
}

// State lives in `Cask2dViewerState` (history breadcrumbs, selected/hovered pin & net, `SchematicProbeState`).
```
- Real-time signal colors: Green for `One` (`1`), Blue for `Zero` (`0`), Red for `Unknown` (`X`), Gray for `HighZ` (`Z`).
- Pin badges render current logic level text directly on block perimeter terminals.
- Breadcrumbs support drilling into submodules (`PushHierarchy`) and popping back (`PopHierarchy`).

### 3.2 Bus Waveform Radix & Dual Cursors (`waveform.rs`)
- **Hexagonal Transition Diamonds**: Multi-bit digital buses render with tapered hexagonal transition caps when changing values.
- **Dual Measurement Cursors**:
  - `Marker A` (solid white line) and `Marker B` (solid cyan line).
  - Measurement badge displays: $\text{Time}_A$, $\text{Time}_B$, $\Delta T = |T_B - T_A|$, and instantaneous frequency $f = \frac{1}{\Delta T}$.

---

### 3.3 Owned documents and lifecycle (`document.rs`)

`AppState` owns one sorted document store keyed by stable `TabId`. Its boxed `TabDocument` variants cover text editors, waveforms, consoles, geometry, schematics, sketches, and Fresco views. `TabManager` retains display order, selection, titles, paths, and dirty indicators; welcome and settings tabs have no document payload.

`IWorkbenchDocument` provides `IsDirty`, `RequiresCloseConfirmation`, and `CancelJobs`. Sketches retain their existing save/discard/cancel policy. Editor documents own their dirty flag and synchronize the tab indicator through edit/save messages. The existing editor close policy is retained. Removal, replacement inside the store, clearing the store, and dropping it cancel owned jobs through the same lifecycle contract. Sketch generation/token and geometry token checks still reject stale results after closing a tab.

The former public per-viewer maps are replaced by typed accessors such as `Editor`, `SketchMut`, `Console`, `Geometry`, and `Fresco`, plus corresponding count methods. `Documents` exposes borrowed entries in ID order; use `TabManager::tabs` for display order. `SetDocument` attaches a payload to an existing empty tab after checking its kind, and rejects duplicate or orphan attachments while cancelling the rejected payload's jobs. Use the normal application messages for opening, editing, saving, and closing documents.

## 4. Feature-by-Feature Deep Dive

### 4.1 Sorted USeg Sketch Canvas (`sketch_canvas.rs`)
Eliminates interior mutability and heap-allocating maps:
1. When sketch entities (lines, arcs, circles) are drawn, adaptive sagitta tessellation generates discrete curve segments.
2. Curve segments are packed into a sorted `Buff<CurveCacheEntry>` keyed by entity ID.
3. Entity picking and rendering search the cache via binary search in $O(\log N)$ time with zero `RefCell` or `HashMap` allocations.

### 4.2 Interactive EDA Schematic Probing
Allows engineers to debug simulated digital circuits visually:
1. User clicks or hovers over a wire net or pin terminal in `cask_view`.
2. The view queries `SimEngine` for the current 4-state logic level.
3. Wires dynamically illuminate based on signal value.
4. Clicking a complex hierarchical submodule navigates inside it, updating the top breadcrumb trail.

### 4.3 In-Process Python REPL Console
Integrated into the desktop shell for live exploration:
1. Evaluates Python expressions asynchronously via `PythonConsoleEngine`.
2. Automatically injects the active circuit (`session.circuit`) or sketch (`session.sketch`) into Python globals.
3. Streams standard output and formatted error tracebacks directly into the console scrollback pane.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `iced`, `wgpu`, `fenst` (cask & sketch models), `rube` (simulation engine), `python` (console runtime).
- **Downstream Consumers**:
  - Main user executable (`src/main.rs`).
