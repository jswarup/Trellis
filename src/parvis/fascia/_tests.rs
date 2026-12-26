// _tests.rs -----------------------------------------------------------------------------------------

use crate::{jeeves_assert, jeeves_assert_eq, jeeves_println, jeeves_test};
// src/fascia/_test/mod.rs
use crate::fascia::app::{AppMessage, AppState};
#[allow(unused_imports)]
use crate::fascia::explorer::{default_initial_dir, detect_system_roots, is_text_file};
#[allow(unused_imports)]
use crate::fascia::{
    ActivityTab, ExplorerAction, ExplorerState, ExplorerTab, FasciaTheme, FileTreeNode, MenuAction,
    StatusBarInfo, TabBarAction, TabId, TabItem, TabKind, TabManager, ToolBarAction,
    WaveformAction, WaveformState, default_code_font, default_system_font,
};
use crate::silo::IArr;
use std::path::PathBuf;

// Fascia component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------
jeeves_test!( Fascia, CircuitScenePresentationAndThemeAdherence, |ctx| {
    use crate::fascia::{circuit_scene, theme::FasciaTheme};
    use crate::fenst::cask::CaskRenderCommand;
    use crate::fenst::xplr::{CircuitXplr, PortDescriptor, PortDirection, WireDescriptor, Xplr};
    use std::sync::atomic::AtomicBool;

    /// Small gate fixture used to exercise circuit inspection and layout.
    struct MockGate { name: &'static str, kind: &'static str }
    impl Xplr for MockGate {
        fn Name(&self) -> &str { self.name }
        fn Path(&self) -> &str { self.name }
        fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
    }
    impl CircuitXplr for MockGate {
        fn ComponentType(&self) -> &str { self.kind }
        fn Ports(&self) -> Vec<PortDescriptor> {
            vec![
                PortDescriptor::New("in0", PortDirection::In),
                PortDescriptor::New("in1", PortDirection::In),
                PortDescriptor::New("out", PortDirection::Out),
            ]
        }
        fn Wires(&self) -> Vec<WireDescriptor> { Vec::new() }
        fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>> { Vec::new() }
    }

    /// Circuit fixture exposing deterministic ports and connections.
    struct MockCircuit;
    impl Xplr for MockCircuit {
        fn Name(&self) -> &str { "ALU" }
        fn Path(&self) -> &str { "ALU" }
        fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
    }
    impl CircuitXplr for MockCircuit {
        fn ComponentType(&self) -> &str { "Module" }
        fn Ports(&self) -> Vec<PortDescriptor> {
            vec![
                PortDescriptor::New("a", PortDirection::In),
                PortDescriptor::New("b", PortDirection::In),
                PortDescriptor::New("res", PortDirection::Out),
            ]
        }
        fn Wires(&self) -> Vec<WireDescriptor> {
            vec![
                WireDescriptor::New("ALU", "a", "G1", "in0"),
                WireDescriptor::New("ALU", "b", "G1", "in1"),
                WireDescriptor::New("G1", "out", "G2", "in0"),
                WireDescriptor::New("ALU", "b", "G2", "in1"),
                WireDescriptor::New("G2", "out", "ALU", "res"),
            ]
        }
        fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>> {
            vec![
                Box::new(MockGate { name: "G1", kind: "AND" }),
                Box::new(MockGate { name: "G2", kind: "OR" }),
            ]
        }
    }

    let circuit = MockCircuit;
    let palette = FasciaTheme::WindowsDark.palette();

    // 1. Classical 2D Circuit Schematic Presentation
    let schematic = circuit_scene::CircuitSchematic(&circuit, &palette);
    jeeves_assert_eq!(ctx, schematic.NodeCount(), 3);
    jeeves_assert_eq!(ctx, schematic.Nodes()[0].Name(), "ALU");

    let g1 = schematic.Nodes().iter().find(|n| n.Name() == "G1").unwrap();
    let g2 = schematic.Nodes().iter().find(|n| n.Name() == "G2").unwrap();
    jeeves_assert!(ctx, g1.Bounds().x < g2.Bounds().x, "G1 must be left of G2");

    let mut has_lines = false;
    let mut has_rects = false;
    for cmd in schematic.Commands() {
        match cmd {
            CaskRenderCommand::Line { .. } => has_lines = true,
            CaskRenderCommand::Rectangle { .. } => has_rects = true,
            _ => {}
        }
    }
    jeeves_assert!(ctx, has_lines, "Schematic must generate wire lines");
    jeeves_assert!(ctx, has_rects, "Schematic must generate module rectangles");
    jeeves_assert!(ctx, schematic.PinCount() >= 4, "Schematic must generate interactive pins");
    jeeves_assert!(ctx, schematic.WireCount() >= 1, "Schematic must generate interactive wires");

    let first_pin = &schematic.Pins()[0];
    let hit_pin = schematic.FindPinAt(first_pin.Point());
    jeeves_assert!(ctx, hit_pin.is_some(), "Point at pin must hit test");
    jeeves_assert_eq!(ctx, hit_pin.unwrap().PortName(), first_pin.PortName());

    let first_wire = &schematic.Wires()[0];
    let seg = first_wire.Segments()[0];
    let mid_x = (seg.0.x + seg.1.x) * 0.5;
    let mid_y = (seg.0.y + seg.1.y) * 0.5;
    let hit_wire = schematic.FindWireAt(crate::fenst::Point::New(mid_x, mid_y), 3.0);
    jeeves_assert!(ctx, hit_wire.is_some(), "Midpoint of wire segment must hit test");

    // 2. 3D Circuit Geometry Asset Generation
    let asset = circuit_scene::CircuitBuild(&circuit, &AtomicBool::new(false)).unwrap();
    jeeves_assert!(ctx, asset.MaxDepth() >= 2);
    jeeves_assert!(ctx, circuit_scene::CircuitBuild(&circuit, &AtomicBool::new(true)).is_err(), "Cancellation must be respected");
});

//-------------------------------------------------------------------------------------------------
// TabManager lifecycle and operations
#[cfg( feature = "tests")]
jeeves_test!( Fascia, XplrExampleBrowserLifecycle, |ctx| {
    use crate::fascia::examples::{ExampleAction, ExampleBrowser, ExampleCompletion};
    use crate::silo::USeg;

    let mut browser = ExampleBrowser::default();
    let mut exampleIndex = u32::MAX;
    browser.Examples().USeg().Traverse( |index| {
        if browser.Examples()[index].name == "XplrExampleProtocolDemo"
        {
            exampleIndex = index;
        }
    });
    jeeves_assert!( ctx, exampleIndex != u32::MAX);
    let example = browser.Examples()[exampleIndex];
    let _ = browser.Update( ExampleAction::Select( exampleIndex));
    jeeves_assert_eq!( ctx, browser.ResultCount(), 0);
    USeg::FromLen( 2).Traverse( |_| {
        let _ = browser.Update( ExampleAction::Run( exampleIndex));
        let completed = ExampleCompletion::New( Ok( example.Run().unwrap()));
        let _ = browser.Update( ExampleAction::Completed( exampleIndex, completed.clone()));
        let count = browser.ResultCount();
        let _ = browser.Update( ExampleAction::Completed( exampleIndex, completed));
        jeeves_assert_eq!( ctx, browser.ResultCount(), count);
    });
    jeeves_assert_eq!( ctx, browser.ResultCount(), 2);
    jeeves_assert!( ctx, browser.Status().starts_with( "Passed"));
    let first = browser.ResultNode( 0);
    let second = browser.ResultNode( 1);
    jeeves_assert!( ctx, first != second);
    let _ = browser.Update( ExampleAction::Toggle( first));
    jeeves_assert_eq!( ctx, browser.Children( first).Len(), 2);
    jeeves_assert_eq!( ctx, browser.Children( second).Len(), 0);
    let directory = browser.Children( first)[1];
    let _ = browser.Update( ExampleAction::Toggle( directory));
    jeeves_assert_eq!( ctx, browser.Children( directory).Len(), 2);
    let leaf = browser.Children( directory)[0];
    let _ = browser.Update( ExampleAction::Toggle( leaf));
    jeeves_assert!( ctx, browser.Preview().contains( "Config"));
    jeeves_assert!( ctx, browser.Preview().contains( "bytes"));
    let _ = browser.Update( ExampleAction::Toggle( first));
    let _ = browser.Update( ExampleAction::Toggle( first));
    jeeves_assert_eq!( ctx, browser.Children( first)[1], directory);
    let _ = browser.Update( ExampleAction::Run( exampleIndex));
    let _ = browser.Update( ExampleAction::Completed( exampleIndex,
        ExampleCompletion::New( Err( "Deliberate failure".into()))));
    jeeves_assert_eq!( ctx, browser.ResultCount(), 2);
    jeeves_assert!( ctx, browser.Status().contains( "Deliberate failure"));
    let _ = browser.Update( ExampleAction::Run( exampleIndex));
    let _ = browser.Update( ExampleAction::Completed( exampleIndex,
        ExampleCompletion::New( Ok( Box::new( crate::fenst::FsBranch::New(
            "missing://example-fixture".into()))))));
    let missing = browser.ResultNode( 2);
    let _ = browser.Update( ExampleAction::Toggle( missing));
    jeeves_assert!( ctx, browser.Preview().starts_with( "Cannot expand"));
    jeeves_assert_eq!( ctx, browser.Children( missing).Len(), 0);
    let _view = browser.View( FasciaTheme::default().palette());
});

jeeves_test!( Fascia, ExplorerSettingsAndExamplesToggles, |ctx| {
    use crate::fascia::ExplorerState;
    use std::path::PathBuf;

    let mut explorer = ExplorerState::new( PathBuf::from( "src"));
    // Default: Filesystem, Examples, and Settings ON
    jeeves_assert_eq!( ctx, explorer.show_filesystem, true);
    jeeves_assert_eq!( ctx, explorer.show_settings, true);
    jeeves_assert!( ctx, explorer.has_visible_roots());
    jeeves_assert_eq!( ctx, explorer.root_node.name, "Filesystem");

    // Toggle settings off
    explorer.toggle_settings();
    jeeves_assert_eq!( ctx, explorer.show_settings, false);

    // Toggle back on
    explorer.toggle_settings();
    jeeves_assert_eq!( ctx, explorer.show_settings, true);
    jeeves_assert!( ctx, explorer.settings_root.is_some());
    let st_root = explorer.settings_root.as_ref().unwrap();
    jeeves_assert_eq!( ctx, st_root.name, "Settings");

    // Toggle filesystem, examples, and settings off -> all hidden
    explorer.toggle_filesystem();
    if explorer.show_examples { explorer.toggle_examples(); }
    explorer.toggle_settings();
    jeeves_assert_eq!( ctx, explorer.show_filesystem, false);
    jeeves_assert!( ctx, !explorer.has_visible_roots());

    // Toggle filesystem back on
    explorer.toggle_filesystem();
    jeeves_assert_eq!( ctx, explorer.show_filesystem, true);
    jeeves_assert!( ctx, explorer.has_visible_roots());
});

jeeves_test!( Fascia, ExplorerCollapseWhenAllHidden, |ctx| {
    use crate::fascia::{ AppState, AppMessage, ExplorerAction, MenuAction };

    let mut app = AppState::new();
    jeeves_assert!( ctx, app.show_sidebar);
    jeeves_assert!( ctx, app.explorer.show_filesystem);
    jeeves_assert!( ctx, app.explorer.show_settings);

    // Turning off filesystem, examples, and settings collapses the sidebar
    if app.explorer.show_examples {
        app.explorer.toggle_examples();
    }
    let _ = app.update( AppMessage::Explorer( ExplorerAction::ToggleSettings));
    let _ = app.update( AppMessage::Explorer( ExplorerAction::ToggleFilesystem));
    jeeves_assert!( ctx, !app.explorer.show_filesystem);
    jeeves_assert!( ctx, !app.explorer.has_visible_roots());
    jeeves_assert!( ctx, !app.show_sidebar);

    // Opening explorer tab via ActivityTab or Menu does not open it if all views are disabled
    let _ = app.update( AppMessage::SelectActivityTab( crate::fascia::ActivityTab::Explorer));
    jeeves_assert!( ctx, !app.show_sidebar);
    jeeves_assert!( ctx, !app.explorer.has_visible_roots());

    let _ = app.update( AppMessage::Menu( MenuAction::OpenExplorer));
    jeeves_assert!( ctx, !app.show_sidebar);
    jeeves_assert!( ctx, !app.explorer.has_visible_roots());

    // Explorer only opens if at least one view is selected from View drop-down menu
    let _ = app.update( AppMessage::Menu( MenuAction::ToggleExplorerFilesystem));
    jeeves_assert!( ctx, app.show_sidebar);
    jeeves_assert!( ctx, app.explorer.show_filesystem);
    jeeves_assert!( ctx, app.explorer.has_visible_roots());
});

jeeves_test!( Fascia, ExplorerTabsAndCurrentFolderFocus, |ctx| {
    use crate::fascia::{ AppState, AppMessage, ExplorerAction, ExplorerTab, MenuAction, default_initial_dir };

    let mut app = AppState::new();
    let current_dir = default_initial_dir();

    // 1. Current folder should be open and in focus on the filesystem by default
    jeeves_assert_eq!( ctx, app.explorer.active_tab, ExplorerTab::Filesystem);
    jeeves_assert_eq!( ctx, app.explorer.selected_path, Some(current_dir));
    jeeves_assert!( ctx, app.explorer.root_node.is_expanded);

    // 2. Settings is enabled by default; toggling twice focuses Settings tab
    let _ = app.update( AppMessage::Menu( MenuAction::ToggleExplorerSettings));
    jeeves_assert!( ctx, !app.explorer.show_settings);
    let _ = app.update( AppMessage::Menu( MenuAction::ToggleExplorerSettings));
    jeeves_assert!( ctx, app.explorer.show_settings);
    jeeves_assert_eq!( ctx, app.explorer.active_tab, ExplorerTab::Settings);
    jeeves_assert!( ctx, app.explorer.settings_root.is_some());

    // 4. Tab switching within Explorer
    let _ = app.update( AppMessage::Explorer( ExplorerAction::SelectTab( ExplorerTab::Filesystem)));
    jeeves_assert_eq!( ctx, app.explorer.active_tab, ExplorerTab::Filesystem);

    let _ = app.update( AppMessage::Explorer( ExplorerAction::SelectTab( ExplorerTab::Settings)));
    jeeves_assert_eq!( ctx, app.explorer.active_tab, ExplorerTab::Settings);

});

jeeves_test!(Fascia, TabManagerLifecycle, |ctx| {
    let mut manager = TabManager::new();
    // Initial state should have Welcome tab opened
    jeeves_assert_eq!(ctx, manager.tabs().Len(), 1);
    jeeves_assert_eq!(ctx, manager.active_index(), Some(0));
    jeeves_assert_eq!(ctx, manager.active_tab().unwrap().kind, TabKind::Welcome);
    jeeves_assert_eq!(ctx, manager.active_tab().unwrap().title, "Welcome");
    // Open settings tab
    manager.open_settings();
    jeeves_assert_eq!(ctx, manager.tabs().Len(), 2);
    jeeves_assert_eq!(ctx, manager.active_index(), Some(1));
    jeeves_assert_eq!(ctx, manager.active_tab().unwrap().kind, TabKind::Settings);
    // Opening settings again should not duplicate, but focus it
    manager.select_tab(0);
    jeeves_assert_eq!(ctx, manager.active_index(), Some(0));
    manager.open_settings();
    jeeves_assert_eq!(ctx, manager.tabs().Len(), 2);
    jeeves_assert_eq!(ctx, manager.active_index(), Some(1));
    // Open a file
    let file_path = PathBuf::from("src/main.rs");
    let (idx, newly_opened) = manager.open_file(file_path.clone());
    jeeves_assert!(ctx, newly_opened);
    jeeves_assert_eq!(ctx, idx, 2);
    jeeves_assert_eq!(ctx, manager.active_index(), Some(2));
    jeeves_assert_eq!(ctx, manager.active_tab().unwrap().kind, TabKind::FileEditor);
    jeeves_assert_eq!(ctx, manager.active_tab().unwrap().title, "main.rs");
    // Open same file should focus existing
    let (idx2, newly_opened2) = manager.open_file(file_path);
    jeeves_assert!(ctx, !newly_opened2);
    jeeves_assert_eq!(ctx, idx2, 2);
    // Mark dirty
    jeeves_assert!(ctx, !manager.active_tab().unwrap().is_dirty);
    manager.mark_active_dirty(true);
    jeeves_assert!(ctx, manager.active_tab().unwrap().is_dirty);
    manager.mark_active_dirty(false);
    jeeves_assert!(ctx, !manager.active_tab().unwrap().is_dirty);
    // Close tab
    let closed = manager.close_tab(2);
    jeeves_assert!(ctx, closed.is_some());
    jeeves_assert_eq!(ctx, closed.unwrap().title, "main.rs");
    jeeves_assert_eq!(ctx, manager.tabs().Len(), 2);
    jeeves_assert_eq!(ctx, manager.active_index(), Some(1));
    // Close all
    manager.close_all();
    jeeves_assert_eq!(ctx, manager.tabs().Len(), 0);
    jeeves_assert_eq!(ctx, manager.active_index(), None);
    jeeves_assert!(ctx, manager.active_tab().is_none());
});

//-------------------------------------------------------------------------------------------------
// Filesystem explorer operations and tree nodes
jeeves_test!(Fascia, ExplorerTreeOps, |ctx| {
    let roots = detect_system_roots();
    jeeves_assert!(ctx, !roots.is_empty());
    let init_dir = default_initial_dir();
    jeeves_assert!(ctx, init_dir.exists());
    let mut state = ExplorerState::new(init_dir.clone());
    state.refresh();
    jeeves_assert_eq!(ctx, state.root_node.name, "Filesystem");
    jeeves_assert_eq!(ctx, state.root_node.path, PathBuf::from("file://"));
    jeeves_assert!(ctx, state.root_node.is_expanded);
    jeeves_assert!(ctx, state.root_node.is_dir);
    // Setting an explicit root focuses on that directory
    state.set_root(init_dir.clone());
    jeeves_assert_eq!(ctx, state.root_node.path, init_dir);
    jeeves_assert!(ctx, state.root_node.is_expanded);
    jeeves_assert!(ctx, state.root_node.is_dir);
    // Extension text check
    jeeves_assert!(ctx, is_text_file(&PathBuf::from("test.rs")));
    jeeves_assert!(ctx, is_text_file(&PathBuf::from("config.toml")));
    jeeves_assert!(ctx, is_text_file(&PathBuf::from("README.md")));
    // Node icon checks
    let rs_node = FileTreeNode::new(PathBuf::from("lib.rs"), 0);
    jeeves_assert_eq!(ctx, rs_node.icon(), "🦀");
    let toml_node = FileTreeNode::new(PathBuf::from("Cargo.toml"), 0);
    jeeves_assert_eq!(ctx, toml_node.icon(), "⚙");
    let dir_node = FileTreeNode::new(PathBuf::from("src"), 0);
    jeeves_assert_eq!(ctx, dir_node.icon(), "📁");
    let fs_node = FileTreeNode::new(PathBuf::from("file://"), 0);
    jeeves_assert_eq!(ctx, fs_node.icon(), "💻");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, VcdWaveformViewer, XplrExample, |ctx| {
    use crate::fenst::waveform::ParseWaveform;
    use std::sync::Arc;

    let vcd = r#"
$timescale 1ns $end
$scope module top $end
$var wire 1 ! clk $end
$upscope $end
$enddefinitions $end
$dumpvars
0!
$end
#10
1!
#20
0!
"#;
    let model = ParseWaveform("vcd", vcd).expect("VCD should parse");
    let mut waveform = WaveformState::New(Arc::from(model));
    waveform.Update(WaveformAction::SelectSignal(0));
    waveform.Update(WaveformAction::NextChange);
    jeeves_assert_eq!(ctx, waveform.CursorTime(), 10);
    waveform.Update(WaveformAction::NextChange);
    jeeves_assert_eq!(ctx, waveform.CursorTime(), 20);
    waveform.Update(WaveformAction::PreviousChange);
    jeeves_assert_eq!(ctx, waveform.CursorTime(), 10);
    let tab = TabItem::new_file(TabId(99), PathBuf::from("trace.vcd"));
    jeeves_assert_eq!(ctx, tab.kind, TabKind::VcdViewer);
    jeeves_assert_eq!(ctx, tab.icon, "VCD");
    return Ok( Box::new( crate::fenst::example::ExampleText::New(
        "Follow transitions in a waveform", "example://Fascia/VcdWaveformViewer", "vcd",
        vcd,
    )));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ExplorerOpensVcdWaveform, |ctx| {
    let path = std::env::temp_dir().join(format!("trellis-fascia-{}.vcd", std::process::id()));
    std::fs::write(
        &path,
        "$timescale 1ns $end\n$scope module top $end\n$var wire 1 ! clk $end\n$upscope $end\n$enddefinitions $end\n#0\n0!\n",
    )
    .expect( "temporary VCD should be writable");
    let mut app = AppState::new();
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(path.clone())));
    jeeves_assert_eq!(ctx, app.explorer.selected_path, Some(path.clone()));
    jeeves_assert_eq!(
        ctx,
        app.tab_manager.active_tab().unwrap().kind,
        TabKind::VcdViewer
    );
    jeeves_assert!(
        ctx,
        app.Waveform(app.tab_manager.active_tab().unwrap().id).is_some()
    );
    std::fs::remove_file(path).expect("temporary VCD should be removable");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ExplorerOpensPtsViewer, |ctx| {
    let path = std::env::temp_dir().join(format!("trellis-fascia-{}.pts", std::process::id()));
    std::fs::write(&path, "2\n0 0 0\n10 20 30\n").expect("temporary PTS should be writable");
    let mut app = AppState::new();
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(path.clone())));
    let tab = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, tab.kind, TabKind::PtsViewer);
    let id = tab.id;
    jeeves_assert!(ctx, app.Geometry(id).unwrap().Asset().is_none());
    let loaded = iced::futures::executor::block_on(crate::fascia::geometry_load::Load(
        path.clone(),
        app.Geometry(id).unwrap().Cancellation(),
    ));
    let _ = app.update( AppMessage::GeometryPrepared( id, app.Geometry( id).unwrap().Cancellation(), loaded));
    jeeves_assert_eq!(
        ctx,
        app.Geometry(id).unwrap().Asset().unwrap().VertexCount(),
        2
    );
    std::fs::remove_file(path).expect("temporary PTS should be removable");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ExplorerOpensE57Viewer, |ctx| {
    let     path = std::env::temp_dir().join(format!("trellis-fascia-{}.e57", std::process::id()));
    let     mut logical = [0u8; 2040];
    // 1-point double-precision E57 fixture
    let     secBytes = 32u64 + 28u64; // header(12) + 3*8(24) = 36? Wait: 3 fields -> header=12, 3*8=24 => 36
    let     _ = secBytes;
    let     pktLen = 36u16;
    let     secBytes = 32u64 + pktLen as u64;
    logical[48] = 1;
    logical[56..64].copy_from_slice(&secBytes.to_le_bytes());
    logical[64..72].copy_from_slice(&80u64.to_le_bytes());
    logical[80] = 1;
    logical[82..84].copy_from_slice(&(pktLen - 1).to_le_bytes());
    logical[84..86].copy_from_slice(&3u16.to_le_bytes());
    logical[86..88].copy_from_slice(&8u16.to_le_bytes());
    logical[88..90].copy_from_slice(&8u16.to_le_bytes());
    logical[90..92].copy_from_slice(&8u16.to_le_bytes());
    logical[92..100].copy_from_slice(&1.0f64.to_le_bytes());
    logical[100..108].copy_from_slice(&2.0f64.to_le_bytes());
    logical[108..116].copy_from_slice(&3.0f64.to_le_bytes());
    let     xml = r#"<e57Root><data3D><vectorChild><points type="CompressedVector" fileOffset="48" recordCount="1"><prototype><cartesianX type="Float" precision="double"/><cartesianY type="Float" precision="double"/><cartesianZ type="Float" precision="double"/></prototype><codecs/></points></vectorChild></data3D></e57Root>"#;
    logical[120..120 + xml.len()].copy_from_slice(xml.as_bytes());
    let     mut file = [0u8; 2048];
    logical[..8].copy_from_slice(b"ASTM-E57");
    logical[8..16].copy_from_slice(&1u64.to_le_bytes());
    logical[16..24].copy_from_slice(&(file.len() as u64).to_le_bytes());
    logical[24..32].copy_from_slice(&120u64.to_le_bytes());
    logical[32..40].copy_from_slice(&(xml.len() as u64).to_le_bytes());
    logical[40..48].copy_from_slice(&1024u64.to_le_bytes());
    logical.chunks(1020).enumerate().for_each(|(i, page)| {
        let     start = i * 1024;
        file[start..start + 1020].copy_from_slice(page);
        file[start + 1020..start + 1024].copy_from_slice(&crc32c::crc32c(page).to_be_bytes());
    });
    std::fs::write(&path, file).expect("temporary E57 should be writable");

    let     mut app = AppState::new();
    let     _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(path.clone())));
    let     tab = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, tab.kind, TabKind::PtsViewer);
    let     id = tab.id;
    jeeves_assert!(ctx, app.Geometry(id).unwrap().Asset().is_none());
    let     loaded = iced::futures::executor::block_on(crate::fascia::geometry_load::Load(
        path.clone(),
        app.Geometry(id).unwrap().Cancellation(),
    ));
    let     _ = app.update(AppMessage::GeometryPrepared(id, app.Geometry(id).unwrap().Cancellation(), loaded));
    let     asset = app.Geometry(id).unwrap().Asset().unwrap();
    jeeves_assert_eq!(ctx, asset.VertexCount(), 1);
    jeeves_assert!(ctx, asset.IsPointCloud());
    std::fs::remove_file(path).expect("temporary E57 should be removable");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ExplorerOpensObjViewer, |ctx| {
    let path = std::env::temp_dir().join(format!("trellis-fascia-{}.obj", std::process::id()));
    std::fs::write(&path, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n")
        .expect("temporary OBJ should be writable");
    let mut app = AppState::new();
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(path.clone())));
    let tab = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, tab.kind, TabKind::ObjViewer);
    let id = tab.id;
    jeeves_assert!(ctx, app.Geometry(id).unwrap().Asset().is_none());
    let loaded = iced::futures::executor::block_on(crate::fascia::geometry_load::Load(
        path.clone(),
        app.Geometry(id).unwrap().Cancellation(),
    ));
    let _ = app.update( AppMessage::GeometryPrepared( id, app.Geometry( id).unwrap().Cancellation(), loaded));
    jeeves_assert_eq!(
        ctx,
        app.Geometry(id).unwrap().Asset().unwrap().VertexCount(),
        3
    );
    jeeves_assert_eq!(
        ctx,
        app.Geometry(id).unwrap().Asset().unwrap().FaceCount(),
        1
    );
    std::fs::remove_file(path).expect("temporary OBJ should be removable");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, GeometryCancellationAndStaleResults, |ctx| {
    use crate::fenst::geometry::LoadGeometry;
    use std::sync::{Arc, atomic::Ordering};
    let mut app = AppState::new();
    let _ = app.update(AppMessage::OpenFile(PathBuf::from("pending.pts")));
    let id = app.tab_manager.active_tab().unwrap().id;
    let token = app.Geometry(id).unwrap().Cancellation();
    let _ = app.update(AppMessage::CloseActiveTab);
    jeeves_assert!(ctx, token.load(Ordering::Acquire));
    let asset = Arc::new(LoadGeometry("pts", "0 0 0\n").unwrap());
    let _ = app.update( AppMessage::GeometryPrepared( id, token.clone(), Ok( asset)));
    jeeves_assert!(ctx, app.Geometry(id).is_none());
    let result = iced::futures::executor::block_on(crate::fascia::geometry_load::Load(
        PathBuf::from("missing.pts"),
        token,
    ));
    jeeves_assert!(ctx, result.is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, GeometryResultsStayWithTheirTab, |ctx| {
    use crate::fascia::geometry_view::GeometryAction;
    use crate::fenst::geometry::LoadGeometry;
    use std::sync::Arc;
    let mut app = AppState::new();
    let _ = app.update(AppMessage::OpenFile(PathBuf::from("first.pts")));
    let first = app.tab_manager.active_tab().unwrap().id;
    let _ = app.update(AppMessage::OpenFile(PathBuf::from("second.obj")));
    let second = app.tab_manager.active_tab().unwrap().id;
    let status = app.status_info.message.clone();
    let asset = Arc::new(LoadGeometry("pts", "0 0 0\n1 1 1\n").unwrap());
    let _ = app.update( AppMessage::GeometryPrepared( first, app.Geometry( first).unwrap().Cancellation(), Ok( asset.clone())));
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().id, second);
    jeeves_assert_eq!(ctx, app.status_info.message, status);
    jeeves_assert_eq!(
        ctx,
        app.Geometry(first).unwrap().Asset().unwrap().VertexCount(),
        2
    );
    jeeves_assert!(ctx, app.Geometry(second).unwrap().Asset().is_none());
    let _ = app.update(AppMessage::Geometry(second, GeometryAction::Cancel));
    let _ = app.update( AppMessage::GeometryPrepared( second, app.Geometry( second).unwrap().Cancellation(), Ok( asset)));
    jeeves_assert!(ctx, app.Geometry(second).unwrap().Asset().is_none());
    jeeves_assert!(ctx, app.Geometry(second).unwrap().Error().is_some());
    let _ = app.update(AppMessage::OpenFile(PathBuf::from("first.pts")));
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().id, first);
    jeeves_assert_eq!(
        ctx,
        app.Geometry(first).unwrap().Asset().unwrap().VertexCount(),
        2
    );
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, GeometryCameraFitAndNavigation, |ctx| {
    use crate::fascia::camera::ViewCamera;
    use glam::{Mat4, Vec3};
    let mut camera = ViewCamera::default();
    [0.3f32, 1.0, 3.0].iter().copied().for_each(|aspect| {
        camera.Fit(aspect);
        let matrix = Mat4::from_cols_array(&camera.Matrix(aspect));
        [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z]
            .iter()
            .for_each(|p| {
                let clip = matrix.project_point3(*p);
                jeeves_assert!(
                    ctx,
                    clip.x.abs() < 1.0 && clip.y.abs() < 1.0 && clip.z > 0.0 && clip.z < 1.0
                );
            });
    });
    let before = camera.Matrix(1.0);
    camera.Orbit(40.0, 20.0);
    camera.Pan(10.0, 5.0, 600.0);
    camera.Zoom(4.0);
    camera.ToggleProjection();
    jeeves_assert!(ctx, before != camera.Matrix(1.0));
    jeeves_assert!(ctx, camera.Matrix(1.0).iter().all(|v| v.is_finite()));
    camera.Zoom(10000.0);
    jeeves_assert!(ctx, camera.Matrix(1.0).iter().all(|v| v.is_finite()));
});

//-------------------------------------------------------------------------------------------------
jeeves_test!( Fascia, GeometryScreenNavigation, |ctx| {
    use crate::fascia::camera::ViewCamera;
    use glam::{ Mat4, Quat, Vec2, Vec3 };

    let     project = |camera: ViewCamera, point: Vec3| {
        let     clip = Mat4::from_cols_array( &camera.Matrix( 1.5)).project_point3( point);
        Vec2::new( clip.x * 450.0, -clip.y * 300.0)
    };
    crate::silo::USeg::FromLen( 6).Traverse( |axis| {
        let     mut camera = ViewCamera::default();
        camera.SetAxis( axis);
        let     near = Quat::from_array( camera.Orientation()) * Vec3::Z * 0.5;
        camera.Orbit( 25.0, 0.0);
        let     moved = project( camera, near);
        jeeves_assert!( ctx, moved.x > 1.0 && moved.y.abs() < 0.001);
        camera.Orbit( 0.0, 25.0);
        assert!( project( camera, near).y > 1.0);
        crate::silo::USeg::FromLen( 2).Traverse( |_| {
            let     target = Vec3::from_array( camera.Target());
            let     drag = Vec2::new( 126.0, -73.0);
            camera.Pan( drag.x, drag.y, 600.0);
            assert!( project( camera, target).distance( drag) < 0.001);
            camera.ZoomAt( 3.0, drag.x, drag.y, 600.0);
            assert!( project( camera, target).distance( drag) < 0.001);
            camera.ToggleProjection();
        });
    });
});

jeeves_test!( Fascia, GeometryCompassAndTools, |ctx| {
    use crate::fascia::{ camera::ViewCamera, geometry_nav::SnapAxis, geometry_view::{ DragTool, GeometryViewerState } };
    use iced::{ Point, mouse::Button };
    let     center = Point::new( 100.0, 80.0);
    let     mut camera = ViewCamera::default();
    camera.SetAxis( 0);
    assert_eq!( SnapAxis( camera, center, Point::new( 156.0, 80.0)), 1);
    assert_eq!( SnapAxis( camera, center, Point::new( 100.0, 24.0)), 2);
    assert_eq!( SnapAxis( camera, center, Point::new( 44.0, 80.0)), 4);
    assert_eq!( SnapAxis( camera, center, Point::new( 100.0, 136.0)), 5);
    crate::silo::USeg::FromLen( 6).Traverse( |axis| {
        camera.SetAxis( axis);
        assert_eq!( SnapAxis( camera, center, center), ( axis + 3) % 6);
    });
    assert_eq!( DragTool::Orbit.Resolve( Button::Left, true), Some( DragTool::Pan));
    assert_eq!( DragTool::Pan.Resolve( Button::Left, false), Some( DragTool::Pan));
    assert_eq!( DragTool::Zoom.Resolve( Button::Middle, false), Some( DragTool::Pan));
    assert_eq!( DragTool::Pan.Resolve( Button::Right, true), Some( DragTool::Zoom));
    let     mut state = GeometryViewerState::default();
    let     cloud = crate::fenst::geometry::LoadGeometry( "pts", "0 0 0\n").unwrap();
    state.Complete( Ok( std::sync::Arc::new( cloud)));
    jeeves_assert_eq!( ctx, state.Opacity(), 1.0);
    jeeves_assert_eq!( ctx, state.RootDepth(), 0);
});

//-------------------------------------------------------------------------------------------------
// Theme palettes and font selection
jeeves_test!(Fascia, ThemePaletteVariants, |ctx| {
    jeeves_assert!( ctx, !FasciaTheme::default().is_dark());
    for &theme in FasciaTheme::ALL {
        let palette = theme.palette();
        if theme.is_dark() {
            jeeves_assert!(ctx, palette.text_primary.r > 0.5);
        } else {
            jeeves_assert!(ctx, palette.text_primary.r < 0.5);
        }
        let _sys_font = default_system_font(theme);
        let _code_font = default_code_font(theme);
    }
    let default_theme = FasciaTheme::default();
    jeeves_assert_eq!(ctx, default_theme, FasciaTheme::native_default());
    #[cfg(target_os = "windows")]
    jeeves_assert_eq!(ctx, default_theme, FasciaTheme::WindowsLight);
    #[cfg(not(target_os = "windows"))]
    jeeves_assert_eq!(ctx, default_theme, FasciaTheme::LinuxLight);
});

//-------------------------------------------------------------------------------------------------
// Console test
jeeves_test!(Fascia, Console, Console, |ctx| {
    jeeves_println!(
        ctx,
        "         [Fascia Console Test: Modular UI Shell Active]"
    );
    jeeves_println!(
        ctx,
        "           Supported Themes    : {}",
        FasciaTheme::ALL.len()
    );
    for &theme in FasciaTheme::ALL {
        jeeves_println!(
            ctx,
            "             Theme: {:<20} (Dark: {})",
            theme.display_name(),
            theme.is_dark()
        );
    }
    let roots = detect_system_roots();
    jeeves_println!(ctx, "           System Drive Roots  : {:?}", roots);
    let status = StatusBarInfo::default();
    jeeves_println!(
        ctx,
        "           Default Status      : Branch='{}', Encoding='{}', Indent='{}'",
        status.branch,
        status.encoding,
        status.indentation
    );
});

//-------------------------------------------------------------------------------------------------
// Example test
jeeves_test!(Fascia, Example, Example, |ctx| {
    // 1. Initialize Tab Manager with Welcome and a file
    let mut tab_manager = TabManager::new();
    let file_path = PathBuf::from("src/lib.rs");
    tab_manager.open_file(file_path);
    jeeves_assert_eq!(ctx, tab_manager.tabs().Len(), 2);
    jeeves_assert_eq!(ctx, tab_manager.active_index(), Some(1));
    // 2. Setup Explorer
    let explorer = ExplorerState::new(PathBuf::from("."));
    jeeves_assert!(ctx, explorer.root_node.is_expanded);
    // 3. Setup Theme and Status
    let theme = FasciaTheme::WindowsDark;
    let palette = theme.palette();
    let status = StatusBarInfo {
        branch: "master".to_string(),
        message: "Framework Ready".to_string(),
        line: 42,
        column: 10,
        encoding: "UTF-8",
        indentation: "Spaces: 4",
        language: "Rust".to_string(),
    };
    jeeves_assert_eq!(ctx, theme.is_dark(), true);
    jeeves_assert_eq!(ctx, status.line, 42);
    jeeves_assert_eq!(ctx, status.column, 10);
    jeeves_assert_eq!(ctx, palette.corner_radius, 6.0);
    // If invoked specifically via -e (example mode), launch the interactive GUI app
    let has_e_flag = std::env::args().any(|a| a == "-e");
    let is_headless = std::env::var("TRELLIS_HEADLESS").as_deref() == Ok("1");
    if has_e_flag && !is_headless {
        jeeves_println!(
            ctx,
            "         [Launching Fascia Interactive Desktop GUI Shell...]"
        );
        if let Err(err) = crate::fascia::run_app() {
            jeeves_println!(ctx, "         [Error launching Fascia GUI: {:?}]", err);
        }
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, CaskViewWidgetRender, |ctx| {
    use crate::fascia::cask_view::{CaskRenderer, view_cask_root};
    use crate::fenst::cask::{Cask, Color, LayoutDirection, Padding, Sizing};
    use iced::Length;

    let root = Cask::NewWindow("view_test")
        .WithDirection(LayoutDirection::TopToBottom)
        .WithSize(Sizing::Fixed(300.0), Sizing::Fixed(200.0))
        .WithPadding(Padding::All(8.0))
        .WithBackground(Color::Hex(0x282A36))
        .WithBorder(Color::Hex(0x6272A4), 1.0)
        .WithChild(
            Cask::NewLabel("lbl", "Fascia Cask Canvas View")
                .WithTextColor(Color::WHITE)
                .WithFontSize(14.0)
        );

    let renderer = CaskRenderer::FromRoot(&root, 0.0, 0.0);
    jeeves_assert_eq!(ctx, renderer.Commands().len(), 3);

    let _element: iced::Element<'_, ()> = view_cask_root(&root, 0.0, 0.0, Length::Fill, Length::Fill);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, ExplorerOpensExamplesWorkspace, |ctx| {
    let mut app = AppState::new();
    let _ = app.update( AppMessage::Explorer( ExplorerAction::OpenWorkspace));
    jeeves_assert_eq!( ctx, app.active_activity_tab, Some( crate::fascia::ActivityTab::Examples));
    jeeves_assert!( ctx, app.show_sidebar);
    jeeves_assert_eq!( ctx, app.explorer.active_tab, ExplorerTab::Examples);

    // Clicking a Fresco example opens it directly in the Content-Pane MathView
    let _ = app.update( AppMessage::OpenOutputLink( "example://Fresco/SymbolicParsingAndDag".to_string()));
    jeeves_assert_eq!( ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::FrescoViewer);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, CaskViewerTabAndState, |ctx| {
    use crate::fascia::geometry_view::{GeometryAction, GeometryViewerState, ViewGeometry};
    use crate::fascia::tabs::{TabKind, TabManager};
    use crate::fascia::theme::FasciaTheme;
    use std::path::PathBuf;

    let path = PathBuf::from("Cargo.toml");
    let mut manager = TabManager::new();

    // Open Cask viewer tab
    let (idx, is_new, id) = manager.open_cask(path.clone());
    jeeves_assert!(ctx, is_new);
    jeeves_assert_eq!(ctx, idx, 1); // After initial welcome tab

    let active_tab = manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, active_tab.kind, TabKind::CaskViewer);
    jeeves_assert_eq!(ctx, active_tab.icon, "📦");
    jeeves_assert!(ctx, active_tab.title.contains("Cask"));

    // Opening same path again focuses existing tab
    let (idx2, is_new2, id2) = manager.open_cask(path.clone());
    jeeves_assert!(ctx, !is_new2);
    jeeves_assert_eq!(ctx, idx, idx2);
    jeeves_assert_eq!(ctx, id, id2);

    let mut state = GeometryViewerState::default();
    let root = crate::fenst::cask::Cask::NewWindow( "root");
    let scene = crate::fenst::cask_scene::CaskScene::FromRoot( &root).unwrap();
    let asset = crate::fascia::cask_scene::Build( scene, &state.Cancellation()).unwrap();
    state.Complete( Ok( std::sync::Arc::new( asset)));
    jeeves_assert_eq!( ctx, state.RootDepth(), 1);
    jeeves_assert_eq!( ctx, state.MaxDepth(), 1);
    let palette = FasciaTheme::WindowsDark.palette();
    let _viewer: iced::Element<'_, GeometryAction> = ViewGeometry( id.0, &state, palette, |act| act);
});


//-------------------------------------------------------------------------------------------------
jeeves_test!( Fascia, CaskSampledMeshAndSharedControls, |ctx| {
    use crate::fascia::{
        cask_scene,
        geometry_view::{GeometryAction, GeometryViewerState, PointColor},
    };
    use crate::fenst::cask::Cask;
    use crate::fenst::cask_scene::CaskScene;
    use crate::silo::{IArr, USeg};
    use crate::swarm::viewport::RenderMode;
    use std::sync::{Arc, atomic::AtomicBool};
    let mut root = Cask::NewWindow( "leaf");
    USeg::FromLen( 6).Traverse( |i| {
        root = Cask::NewWindow( format!( "ancestor {i}")).WithChild( std::mem::replace( &mut root, Cask::NewWindow( "unused")));
    });
    let mut scene = CaskScene::FromRoot( &root).unwrap();
    scene.Layout( &AtomicBool::new( false), |_| [20.0, 20.0]).unwrap();
    let asset = cask_scene::Mesh( &scene, &AtomicBool::new( false)).unwrap();
    jeeves_assert_eq!( ctx, asset.MaxDepth(), 7);
    jeeves_assert_eq!( ctx,
                      asset.DrawCounts( 7),
                      [asset.VertexCount(),
                       asset.Triangles().Size(),
                       asset.Edges().Size()]);
    let parentStart = asset.DrawCounts( 5);
    let leafStart = asset.DrawCounts( 6);
    let last = asset.DrawCounts( 7);
    // Surfaces and outlines use 1 segment per cuboid edge (12 triangles, 12 edges).
    // Eight mesh corners and 26 independent point samples per box, at every depth.
    jeeves_assert_eq!( ctx, leafStart[0] - parentStart[0], 8);
    jeeves_assert_eq!( ctx, leafStart[1] - parentStart[1], 12);
    jeeves_assert_eq!( ctx, leafStart[2] - parentStart[2], 12);
    jeeves_assert_eq!( ctx, last[0] - leafStart[0], 8);
    jeeves_assert_eq!( ctx, last[1] - leafStart[1], 12);
    jeeves_assert_eq!( ctx, last[2] - leafStart[2], 12);
    jeeves_assert_eq!( ctx, asset.PointCount(), 7 * 26);
    jeeves_assert_eq!( ctx, asset.PointDrawCount( 0), 26);
    jeeves_assert_eq!( ctx, asset.PointDrawCount( 6) - asset.PointDrawCount( 5), 26);
    jeeves_assert_eq!( ctx, asset.PointDrawCount( u32::MAX), 7 * 26);
    let mut valid = true;
    asset.Triangles().Traverse( |t| {
                         valid &= t[0] < asset.VertexCount()
                                  && t[1] < asset.VertexCount()
                                  && t[2] < asset.VertexCount();
                         valid &= t[0] != t[1] && t[1] != t[2] && t[0] != t[2];
                     });
    jeeves_assert!( ctx, valid);
    let mut state = GeometryViewerState::default();
    let asset = Arc::new( asset);
    state.Complete( Ok( asset.clone()));
    state.Update( GeometryAction::Resize( 800.0, 600.0));
    jeeves_assert_eq!( ctx, state.RootDepth(), 7);
    jeeves_assert_eq!( ctx, state.MaxDepth(), 4);
    state.Update( GeometryAction::Orbit( 0.2, 0.1));
    let camera = state.CameraMatrix();
    USeg::FromLen( 201).Traverse( |i| {
                          state.Update( GeometryAction::Opacity( i as f32 / 200.0));
                          jeeves_assert_eq!( ctx, state.Opacity(), i as f32 / 200.0);
                      });
    state.Update( GeometryAction::MaxDepth( u32::MAX));
    jeeves_assert_eq!( ctx, state.MaxDepth(), 7);
    jeeves_assert_eq!( ctx, state.CameraMatrix(), camera);
    jeeves_assert!( ctx, std::ptr::eq( state.Asset().unwrap(), asset.as_ref()));
    state.Update( GeometryAction::MaxDepth( 0));
    jeeves_assert_eq!( ctx, state.MaxDepth(), 1);
    state.Update( GeometryAction::Mode( RenderMode::Points));
    state.Update( GeometryAction::Color( PointColor::Height));
    state.Update( GeometryAction::PointSize( 8.0));
    state.Update( GeometryAction::Pan( 5.0, 8.0));
    state.Update( GeometryAction::Zoom( 1.0));
    state.Update( GeometryAction::Projection);
    state.Update( GeometryAction::Axis( 2));
    let refreshedCamera = state.CameraMatrix();
    let oldToken = state.Cancellation();
    state.BeginReload();
    jeeves_assert!( ctx, oldToken.load( std::sync::atomic::Ordering::Acquire));
    state.Complete( Ok( asset.clone()));
    jeeves_assert_eq!( ctx, state.CameraMatrix(), refreshedCamera);
    jeeves_assert_eq!( ctx, state.MaxDepth(), 1);
    let labelled = cask_scene::Build( CaskScene::FromRoot( &root).unwrap(), &AtomicBool::new( false)).unwrap();
    let labels = labelled.Labels().unwrap();
    jeeves_assert_eq!( ctx, labels.DrawCount( 7), 42);
    jeeves_assert_eq!( ctx, labels.DrawCount( 4), 24);
    let mut ink = false;
    labels.Pixels().Traverse( |pixel| ink |= *pixel != 0);
    jeeves_assert!( ctx, ink);
    jeeves_assert!( ctx,
                   labels.Vertices()[1].Position()[0] > labels.Vertices()[0].Position()[0]);
    jeeves_assert_eq!( ctx,
                      labels.Vertices()[1].Position()[1],
                      labels.Vertices()[0].Position()[1]);
});

//-------------------------------------------------------------------------------------------------
jeeves_test!( Fascia, GeometryRefreshRejectsOldGeneration, |ctx| {
    use crate::fascia::geometry_view::GeometryAction;
    use crate::fenst::geometry::LoadGeometry;
    use std::sync::Arc;
    let mut app = AppState::new();
    let _ = app.update( AppMessage::OpenFile( PathBuf::from( "refresh.pts")));
    let id = app.tab_manager.active_tab().unwrap().id;
    let oldToken = app.Geometry( id).unwrap().Cancellation();
    let _ = app.update( AppMessage::Geometry( id, GeometryAction::Refresh));
    let asset = Arc::new( LoadGeometry( "pts", "0 0 0\n").unwrap());
    let _ = app.update( AppMessage::GeometryPrepared( id, oldToken, Ok( asset.clone())));
    jeeves_assert!( ctx, app.Geometry( id).unwrap().Asset().is_none());
    let current = app.Geometry( id).unwrap().Cancellation();
    let _ = app.update( AppMessage::GeometryPrepared( id, current.clone(), Ok( asset)));
    let _ = app.update( AppMessage::GeometryPrepared( id, current, Err( "Duplicate reply".into())));
    jeeves_assert!( ctx, app.Geometry( id).unwrap().Asset().is_some());
    jeeves_assert!( ctx, app.Geometry( id).unwrap().ReloadError().is_none());
    jeeves_assert!( ctx, app.output.Entries().Any( |entry| entry.message.contains( "newer load requested")));
    jeeves_assert!( ctx, app.output.Entries().Any( |entry| entry.message.contains( "load already finished")));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, GeometryRefreshFailurePreservesScene, |ctx| {
    use crate::fascia::geometry_view::{GeometryAction, GeometryViewerState, ViewGeometry};
    use crate::fenst::geometry::LoadGeometry;
    use std::sync::{Arc, atomic::Ordering};
    let asset = Arc::new( LoadGeometry( "pts", "0 0 0\n").unwrap());
    let mut state = GeometryViewerState::default();
    state.Complete( Ok( asset.clone()));
    state.Update( GeometryAction::Resize( 800.0, 600.0));
    state.Update( GeometryAction::Orbit( 12.0, 8.0));
    state.Update( GeometryAction::Opacity( 0.4));
    let camera = state.CameraMatrix();
    state.BeginReload();
    jeeves_assert!( ctx, state.IsLoading());
    state.Complete( Err( "Directory is no longer readable.".into()));
    jeeves_assert!( ctx, state.Error().is_none());
    jeeves_assert_eq!( ctx, state.ReloadError(), Some( "Directory is no longer readable."));
    jeeves_assert!( ctx, !state.IsLoading());
    jeeves_assert!( ctx, std::ptr::eq( state.Asset().unwrap(), asset.as_ref()));
    jeeves_assert_eq!( ctx, state.CameraMatrix(), camera);
    jeeves_assert_eq!( ctx, state.Opacity(), 0.4);
    let _: iced::Element<'_, GeometryAction> = ViewGeometry( 1, &state,
        FasciaTheme::WindowsLight.palette(), |action| action);
    let token = state.BeginReload();
    jeeves_assert!( ctx, state.ReloadError().is_none());
    state.Update( GeometryAction::Cancel);
    jeeves_assert!( ctx, token.load( Ordering::Acquire));
    jeeves_assert!( ctx, state.Error().is_none());
    jeeves_assert!( ctx, state.ReloadError().unwrap().contains( "Refresh cancelled"));
    state.Complete( Err( "Stale failure".into()));
    jeeves_assert!( ctx, !state.ReloadError().unwrap().contains( "Stale"));
    state.BeginReload();
    state.Complete( Ok( asset));
    jeeves_assert!( ctx, state.ReloadError().is_none());
    jeeves_assert_eq!( ctx, state.CameraMatrix(), camera);
    jeeves_assert_eq!( ctx, state.Opacity(), 0.4);
    state.Update( GeometryAction::GpuError( "GPU unavailable".into()));
    jeeves_assert_eq!( ctx, state.Error(), Some( "GPU unavailable"));
    let mut initial = GeometryViewerState::default();
    initial.Complete( Err( "File missing".into()));
    jeeves_assert_eq!( ctx, initial.Error(), Some( "File missing"));
    jeeves_assert!( ctx, initial.ReloadError().is_none());
    initial.BeginReload();
    initial.Update( GeometryAction::Cancel);
    jeeves_assert!( ctx, initial.Error().unwrap().contains( "Retry"));
});

//-------------------------------------------------------------------------------------------------

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, CaskBoundedConstruction, |ctx| {
    use crate::fascia::cask_scene;
    use crate::fenst::cask_scene::{CaskScene, ICaskHierarchy};
    use crate::silo::USeg;
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    /// Fixed hierarchy fixture used to check traversal and placement.
    struct Hierarchy
    {
        _Nodes: u32,
        _Chain: bool,
    }

    impl ICaskHierarchy for Hierarchy
    {
        type Node = u32;

        fn Label( &self, node: u32) -> String
        {
            format!( "node {node}")
        }

        // Span children
        fn SpanChildren( &self, node: u32, mut visit: impl FnMut( u32) -> bool)
        {
            if self._Chain
            {
                if node + 1 < self._Nodes
                {
                    visit( node + 1);
                }
            }
            else if node == 0
            {
                USeg::WithLen( 1, self._Nodes - 1).Span( visit);
            }
        }
    }

    let cancelled = AtomicBool::new( false);
    USeg::FromLen( 2).Traverse( |case| {
        let source = Hierarchy { _Nodes: if case == 0 { 1000 } else { 10_000 },
                                 _Chain: case == 0 };
        let started = Instant::now();
        let mut scene = CaskScene::FromHierarchy( &source, 0, &cancelled).unwrap();
        scene.Layout( &cancelled, |_| [20.0, 20.0]).unwrap();
        let asset = cask_scene::Mesh( &scene, &cancelled).unwrap();
        jeeves_assert_eq!( ctx, asset.VertexCount(), source._Nodes * 8);
        jeeves_assert_eq!( ctx, asset.PointCount(), source._Nodes * 26);
        jeeves_assert_eq!( ctx, asset.FaceCount(), source._Nodes * 12);
        jeeves_assert_eq!( ctx, asset.Edges().Size(), source._Nodes * 12);
        jeeves_assert_eq!( ctx, asset.PointDrawCount( 1), 26);
        jeeves_assert_eq!( ctx, asset.PointDrawCount( u32::MAX), source._Nodes * 26);
        jeeves_assert_eq!( ctx, asset.MaxDepth(), if source._Chain { source._Nodes } else { 2 });
        // Every generated triangle remains outward-facing after normalization.
        let mut outward = true;
        asset.Triangles().USeg().Traverse( |index| {
            let face = asset.Triangles()[index];
            let a = glam::Vec3::from_array( asset.Vertices()[face[0]].Position());
            let b = glam::Vec3::from_array( asset.Vertices()[face[1]].Position());
            let c = glam::Vec3::from_array( asset.Vertices()[face[2]].Position());
            let base = index / 12 * 8;
            let center = ( glam::Vec3::from_array( asset.Vertices()[base].Position())
                           + glam::Vec3::from_array( asset.Vertices()[base + 7].Position())) * 0.5;
            outward &= ( b - a).cross( c - a).dot( a - center) > 0.0;
        });
        jeeves_assert!( ctx, outward);
        jeeves_assert!( ctx, cask_scene::Mesh( &scene, &AtomicBool::new( true)).is_err());
        jeeves_println!( ctx, "{}: {} nodes, {} surface vertices, {} samples, {:?}",
                        if source._Chain { "Deep" } else { "Wide" }, source._Nodes,
                        asset.VertexCount(), asset.PointCount(), started.elapsed());
    });
});

jeeves_test!( Fascia, CaskConstructionPreflight, |ctx| {
    use crate::fascia::cask_scene;
    use crate::fenst::{cask::Cask, cask_scene::CaskScene};
    use std::sync::atomic::AtomicBool;
    let cancelled = AtomicBool::new( false);
    let root = Cask::NewWindow( "Unmeasured");
    let scene = CaskScene::FromRoot( &root).unwrap();
    jeeves_assert!( ctx, cask_scene::Mesh( &scene, &cancelled).is_err());
    let root = Cask::NewWindow( "W".repeat( 1000));
    let scene = CaskScene::FromRoot( &root).unwrap();
    jeeves_assert!( ctx, cask_scene::Build( scene, &cancelled).unwrap_err().contains( "atlas"));
    let scene = CaskScene::FromRoot( &root).unwrap();
    jeeves_assert!( ctx, cask_scene::Build( scene, &AtomicBool::new( true)).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, CaskSceneViewBoxMeshAdaptation, |ctx| {
    use crate::fascia::{camera::ViewCamera, cask_scene};
    use crate::fenst::{cask::Cask, cask_scene::CaskScene};
    use crate::silo::USeg;
    use std::sync::atomic::AtomicBool;

    let mut branch = Cask::NewWindow( "deep_leaf");
    USeg::FromLen( 4).Traverse( |i| {
        branch = Cask::NewWindow( format!( "node {i}")).WithChild( std::mem::replace( &mut branch, Cask::NewWindow( "unused")));
    });
    let root = Cask::NewWindow( "root")
        .WithChild( branch)
        .WithChild( Cask::NewWindow( "sibling"));

    let full_scene = CaskScene::FromRoot( &root).unwrap();
    let full_asset = cask_scene::Build( full_scene, &AtomicBool::new( false)).unwrap();
    jeeves_assert_eq!( ctx, full_asset.MaxDepth(), 6);

    let camera = ViewCamera::default();
    let vb = camera.ViewBox( [800.0, 600.0], full_asset.Bounds())
        .WithMinPixelThreshold( 20.0);

    let scene_for_vb = CaskScene::FromRoot( &root).unwrap();
    let adapted = cask_scene::BuildWithViewBox( scene_for_vb, &vb, &AtomicBool::new( false)).unwrap();

    jeeves_assert!( ctx, adapted.VertexCount() <= full_asset.VertexCount());
    jeeves_assert!( ctx, adapted.FaceCount() <= full_asset.FaceCount());
    jeeves_assert!( ctx, adapted.MaxDepth() <= full_asset.MaxDepth());
    jeeves_assert_eq!( ctx, adapted.Bounds(), full_asset.Bounds());

    let v_scale = camera.ViewScale( 600.0, full_asset.Bounds());
    jeeves_assert!( ctx, v_scale.is_finite() && v_scale > 0.0);
    jeeves_assert_eq!( ctx, vb.Depth(), 100.0 * vb.MaxViewDimension());

    // 2. Test scale along depth heuristic:
    // If worldview scale along far depth falls below pixel threshold, far depth is uniformly chosen.
    let high_thresh_scale = camera.ViewScaleWithThreshold( 600.0, full_asset.Bounds(), 1000.0);
    jeeves_assert!( ctx, high_thresh_scale >= v_scale,
                    "Scale taking worldview below threshold along far depth must uniformly assume far depth");

    // 3. Test GPU memory threshold capping on 3D Cask mesh generation:
    let capped_vb = camera.ViewBoxWithThreshold( [800.0, 600.0], full_asset.Bounds(), 0.0, 3 * crate::fenst::cask_scene::ViewBox::GPU_BYTES_PER_NODE);
    let scene_capped = CaskScene::FromRoot( &root).unwrap();
    let capped_asset = cask_scene::BuildWithViewBox( scene_capped, &capped_vb, &AtomicBool::new( false)).unwrap();
    jeeves_assert!( ctx, capped_asset.VertexCount() <= 3 * 8,
                    "GPU memory threshold must bound generated mesh vertices");
    jeeves_assert!( ctx, capped_asset.VertexCount() < full_asset.VertexCount());
    return;
});

jeeves_test!( Fascia, PythonConsoleTrayPreservesSession, |ctx| {
    #[cfg(feature = "python")]
    use crate::fascia::python_console::ConsoleExecutionResult;
    use crate::fascia::bottom_tray::{BottomTab, BottomTrayAction};
    use crate::fascia::command::CommandId;
    use crate::fascia::python_console::PythonConsoleAction;

    let mut app = AppState::new();
    let active = app.tab_manager.active_tab().unwrap().id;
    let _ = app.update(AppMessage::Menu(MenuAction::OpenPythonConsole));
    jeeves_assert!(ctx, app.show_bottom_tray);
    jeeves_assert_eq!(ctx, app.active_bottom_tab, BottomTab::PythonConsole);
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().id, active);
    jeeves_assert_eq!(ctx, app.ConsoleCount(), 0);

    let _ = app.update(AppMessage::TrayPythonConsole(PythonConsoleAction::InputChanged("2 + 3".to_string())));
    jeeves_assert_eq!(ctx, app.console.input_line, "2 + 3");
    let _ = app.update(AppMessage::TrayPythonConsole(PythonConsoleAction::Submit));
    let _ = app.update(AppMessage::BottomTray(BottomTrayAction::Close));
    jeeves_assert!(ctx, !app.show_bottom_tray);

    #[cfg(feature = "python")]
    {
        jeeves_assert!(ctx, app.console.is_running);
        let _ = app.update(AppMessage::TrayPythonConsole(PythonConsoleAction::InputChanged("next".to_string())));
        let _ = app.update(AppMessage::TrayPythonConsole(PythonConsoleAction::Submit));
        jeeves_assert_eq!(ctx, app.console.input_line, "next");
        let result = ConsoleExecutionResult {
            output: "5\n".to_string(),
            is_error: false,
            needs_more_input: false,
        };
        let _ = app.update(AppMessage::TrayPythonConsoleExecuted(result));
        jeeves_assert_eq!(ctx, app.console.history[1].output, "5\n");
        jeeves_assert!(ctx, !app.console.history[1].is_error);
    }
    #[cfg(not(feature = "python"))]
    {
        jeeves_assert!(ctx, app.console.history[1].output.contains("Python support not enabled"));
        jeeves_assert!(ctx, app.console.history[1].is_error);
    }

    let _ = app.update(AppMessage::Command(CommandId::VIEW_OPEN_PYTHON_CONSOLE));
    jeeves_assert!(ctx, app.show_bottom_tray);
    jeeves_assert!(ctx, !app.console.is_running);
    jeeves_assert_eq!(ctx, app.console.history.len(), 2);
    jeeves_assert_eq!(ctx, app.console.history[1].input, "2 + 3");
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().id, active);
    return;
});

jeeves_test!( Fascia, Cask2dCanvasRenderer, |ctx| {
    use crate::fenst::cask2d::{Cask2dLayout, Cask2dOptions};
    use crate::fascia::cask_view::view_cask2d;
    use iced::Length;

    let opts = Cask2dOptions::New().WithMaxDepth(2);
    let layout = Cask2dLayout::FromUri("settings://", &opts).expect("settings layout");
    let _element: iced::Element<'_, ()> = view_cask2d(&layout, Length::Fill, Length::Fill);
    jeeves_assert!(ctx, layout.NodeCount() > 0);
});

jeeves_test!( Fascia, Cask2dTabManagerAndAppIntegration, |ctx| {
    use crate::fascia::app::{AppMessage, AppState};
    use crate::fascia::cask_view::{view_cask2d_tab, Cask2dAction};
    use crate::fascia::explorer::ExplorerAction;
    use crate::fascia::tabs::TabKind;
    use crate::fenst::cask2d::Cask2dLayoutMode;
    use std::path::PathBuf;

    let mut app = AppState::new();

    // 1. Open Cask 2D via explorer action
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenCask2d(PathBuf::from("settings://"))));
    let tab = app.tab_manager.active_tab().expect("active tab");
    jeeves_assert_eq!(ctx, tab.kind, TabKind::Cask2dViewer);
    jeeves_assert_eq!(ctx, app.status_info.language, "Schematic");

    let tab_id = tab.id;
    jeeves_assert!(ctx, app.Cask2d(tab_id).is_some());

    // 2. Interact with Cask 2D viewer state
    let palette = app.palette();
    {
        let viewer = app.Cask2dMut(tab_id).unwrap();
        jeeves_assert!(ctx, viewer.layout.is_some());
        let initial_nodes = viewer.layout.as_ref().unwrap().NodeCount();
        jeeves_assert!(ctx, initial_nodes > 0);

        // Switch layout mode to HorizontalTree
        viewer.Update(Cask2dAction::Mode(Cask2dLayoutMode::HorizontalTree));
        jeeves_assert_eq!(ctx, viewer.mode, Cask2dLayoutMode::HorizontalTree);

        // Switch to VerticalTree
        viewer.Update(Cask2dAction::Mode(Cask2dLayoutMode::VerticalTree));
        jeeves_assert_eq!(ctx, viewer.mode, Cask2dLayoutMode::VerticalTree);

        // Switch to IndentedList
        viewer.Update(Cask2dAction::Mode(Cask2dLayoutMode::IndentedList));
        jeeves_assert_eq!(ctx, viewer.mode, Cask2dLayoutMode::IndentedList);

        // Change max depth
        viewer.Update(Cask2dAction::MaxDepth(2));
        jeeves_assert_eq!(ctx, viewer.max_depth, 2);

        // Test Zoom & Pan
        let initial_zoom = viewer.zoom;
        viewer.Update(Cask2dAction::Zoom(0.2));
        jeeves_assert!(ctx, viewer.zoom > initial_zoom);

        viewer.Update(Cask2dAction::Pan(10.0, -15.0));
        jeeves_assert_eq!(ctx, viewer.pan[0], 50.0);
        jeeves_assert_eq!(ctx, viewer.pan[1], 25.0);

        viewer.Update(Cask2dAction::ResetView);
        jeeves_assert_eq!(ctx, viewer.zoom, 1.0);
        jeeves_assert_eq!(ctx, viewer.pan, [40.0, 40.0]);

        // Fit view
        viewer.Update(Cask2dAction::Resize(1024.0, 768.0));
        viewer.Update(Cask2dAction::FitView);
        jeeves_assert!(ctx, viewer.zoom > 0.0);

        // Node selection
        viewer.Update(Cask2dAction::SelectNode(Some(0)));
        jeeves_assert_eq!(ctx, viewer.selected_idx, Some(0));
        jeeves_assert!(ctx, viewer.SelectedNode().is_some());

        // Pin & net interactive selection
        let pin = crate::fenst::circuit_layout::Cask2dPinNode::New(
            "ALU",
            "A",
            crate::fenst::PortDirection::In,
            crate::fenst::cask::Rect::New(10.0, 10.0, 16.0, 16.0),
            crate::fenst::cask::Point::New(18.0, 18.0),
            "clk_net",
        );
        viewer.Update(Cask2dAction::SelectPin(Some(pin.clone())));
        jeeves_assert!(ctx, viewer.SelectedPin().is_some());
        jeeves_assert_eq!(ctx, viewer.SelectedNet(), Some("clk_net"));
        jeeves_assert_eq!(ctx, viewer.selected_idx, None);

        // Pin & net hover preview
        viewer.Update(Cask2dAction::Hover(Some(pin), Some("clk_net".to_string())));
        jeeves_assert!(ctx, viewer.HoveredPin().is_some());
        jeeves_assert_eq!(ctx, viewer.HoveredNet(), Some("clk_net"));
        viewer.Update(Cask2dAction::Hover(None, None));
        jeeves_assert!(ctx, viewer.HoveredPin().is_none());
        jeeves_assert!(ctx, viewer.HoveredNet().is_none());

        // Net selection
        viewer.Update(Cask2dAction::SelectNet(Some("data_bus".to_string())));
        jeeves_assert!(ctx, viewer.SelectedPin().is_none());
        jeeves_assert_eq!(ctx, viewer.SelectedNet(), Some("data_bus"));

        // Selecting a node clears pin and net selection
        viewer.Update(Cask2dAction::SelectNode(Some(0)));
        jeeves_assert_eq!(ctx, viewer.selected_idx, Some(0));
        jeeves_assert!(ctx, viewer.SelectedPin().is_none());
        jeeves_assert!(ctx, viewer.SelectedNet().is_none());

        // Search query
        viewer.Update(Cask2dAction::Search("theme".to_string()));
        jeeves_assert_eq!(ctx, viewer.search_query, "theme");

        // Theme toggle
        let was_dark = viewer.dark_theme;
        viewer.Update(Cask2dAction::ToggleTheme);
        jeeves_assert_eq!(ctx, viewer.dark_theme, !was_dark);

        // Render tab element
        let _elem: iced::Element<'_, AppMessage> = view_cask2d_tab(
            tab_id,
            viewer,
            palette,
            move |act| AppMessage::Cask2d(tab_id, act),
        );
    }

    // 3. Dispatch Cask2d action through AppState::update
    let _ = app.update(AppMessage::Cask2d(tab_id, Cask2dAction::SelectNode(None)));
    jeeves_assert_eq!(ctx, app.Cask2d(tab_id).unwrap().selected_idx, None);

    // 4. Close tab and verify cleanup
    let active_idx = app.tab_manager.active_index().unwrap();
    let _ = app.update(AppMessage::CloseTab(active_idx));
    jeeves_assert!(ctx, app.Cask2d(tab_id).is_none());
});

//-------------------------------------------------------------------------------------------------
// Theme Menu Static Labels (Zero Allocation)
jeeves_test!( Fascia, ThemeMenuZeroAllocationStaticLabels, |ctx| {
    for &theme in FasciaTheme::ALL {
        let active = theme.menu_label(true);
        let inactive = theme.menu_label(false);
        jeeves_assert!(ctx, active.starts_with("✓ "));
        jeeves_assert!(ctx, inactive.starts_with("   "));
        jeeves_assert!(ctx, active.contains(theme.display_name()));
        jeeves_assert!(ctx, inactive.contains(theme.display_name()));
    }
});

//-------------------------------------------------------------------------------------------------
// Close All Tabs Entry Points Resource Disposal Parity
jeeves_test!( Fascia, CloseAllTabsEntryPointsResourceDisposalParity, |ctx| {
    let mut app_menu = AppState::new();
    let mut app_bar = AppState::new();

    let _ = app_menu.update(AppMessage::NewFile);
    let _ = app_menu.update(AppMessage::NewFile);
    let _ = app_menu.update(AppMessage::OpenPythonConsole);

    let _ = app_bar.update(AppMessage::NewFile);
    let _ = app_bar.update(AppMessage::NewFile);
    let _ = app_bar.update(AppMessage::OpenPythonConsole);

    jeeves_assert_eq!(ctx, app_menu.tab_manager.tabs().Len(), 3);
    jeeves_assert_eq!(ctx, app_bar.tab_manager.tabs().Len(), 3);

    // Close all via Menu on app_menu
    let _ = app_menu.update(AppMessage::Menu(MenuAction::CloseAllTabs));

    // Close all via TabBar on app_bar
    let _ = app_bar.update(AppMessage::TabBar(TabBarAction::CloseAll));

    // Both must dispose all resources identically
    jeeves_assert_eq!(ctx, app_menu.tab_manager.tabs().Len(), 0);
    jeeves_assert_eq!(ctx, app_bar.tab_manager.tabs().Len(), 0);
    jeeves_assert_eq!(ctx, app_menu.EditorCount(), 0);
    jeeves_assert_eq!(ctx, app_bar.EditorCount(), 0);
    jeeves_assert_eq!(ctx, app_menu.ConsoleCount(), 0);
    jeeves_assert_eq!(ctx, app_bar.ConsoleCount(), 0);
    jeeves_assert_eq!(ctx, app_menu.WaveformCount(), 0);
    jeeves_assert_eq!(ctx, app_bar.WaveformCount(), 0);
    jeeves_assert_eq!(ctx, app_menu.Cask2dCount(), 0);
    jeeves_assert_eq!(ctx, app_bar.Cask2dCount(), 0);
    jeeves_assert_eq!(ctx, app_menu.status_info.message, "All tabs closed");
    jeeves_assert_eq!(ctx, app_bar.status_info.message, "All tabs closed");
});

//-------------------------------------------------------------------------------------------------
// Cask2D Hit Test Reverse Draw Order (Nested Child Wins)
jeeves_test!( Fascia, Cask2dHitTestReverseDrawOrderNestedChildWins, |ctx| {
    use crate::fenst::cask::{Point, Rect};
    use crate::fenst::cask2d::{Cask2dLayout, Cask2dNode};

    let parent = Cask2dNode {
        id: "0".to_string(),
        name: "parent_module".to_string(),
        path: "root".to_string(),
        bounds: Rect::New(0.0, 0.0, 200.0, 200.0),
        size: 0,
        depth: 0,
        parent_index: None,
        children_indices: vec![1],
        is_leaf: false,
        extension: String::new(),
    };
    let child = Cask2dNode {
        id: "1".to_string(),
        name: "child_node".to_string(),
        path: "root/child".to_string(),
        bounds: Rect::New(50.0, 50.0, 50.0, 50.0),
        size: 0,
        depth: 1,
        parent_index: Some(0),
        children_indices: vec![],
        is_leaf: true,
        extension: String::new(),
    };
    let layout = Cask2dLayout {
        bounds: Rect::New(0.0, 0.0, 200.0, 200.0),
        nodes: vec![parent, child],
        pins: Vec::new(),
        wires: Vec::new(),
        commands: vec![],
        cask_tree: None,
    };

    // Point inside child (60, 60): hits both parent and child bounds.
    // Reverse draw order must return child (index 1), not parent (index 0).
    let hit_child = layout.FindNodeIndexAt(Point::New(60.0, 60.0));
    jeeves_assert_eq!(ctx, hit_child, Some(1));

    // Point outside child but inside parent (10, 10): hits parent only.
    let hit_parent = layout.FindNodeIndexAt(Point::New(10.0, 10.0));
    jeeves_assert_eq!(ctx, hit_parent, Some(0));

    // Point outside both: hits None.
    let hit_none = layout.FindNodeIndexAt(Point::New(300.0, 300.0));
    jeeves_assert_eq!(ctx, hit_none, None);
});

//-------------------------------------------------------------------------------------------------
// Editor Actual Cursor Position Reporting
jeeves_test!( Fascia, EditorActualCursorPositionReporting, |ctx| {
    use iced::widget::text_editor;

    let mut app = AppState::new();
    let _ = app.update(AppMessage::NewFile);

    // Default cursor is line 1, col 1
    jeeves_assert_eq!(ctx, app.status_info.line, 1);
    jeeves_assert_eq!(ctx, app.status_info.column, 1);

    // Type two characters
    let _ = app.update(AppMessage::EditorAction(text_editor::Action::Edit(text_editor::Edit::Insert('A'))));
    let _ = app.update(AppMessage::EditorAction(text_editor::Action::Edit(text_editor::Edit::Insert('B'))));
    jeeves_assert_eq!(ctx, app.status_info.line, 1);
    jeeves_assert_eq!(ctx, app.status_info.column, 3);

    // Press Enter to go to line 2
    let _ = app.update(AppMessage::EditorAction(text_editor::Action::Edit(text_editor::Edit::Enter)));
    jeeves_assert_eq!(ctx, app.status_info.line, 2);
    jeeves_assert_eq!(ctx, app.status_info.column, 1);
});

//-------------------------------------------------------------------------------------------------
// Cask 2D/3D Theme Palette Adherence
jeeves_test!( Fascia, Cask2dAnd3dThemePaletteAdherence, |ctx| {
    use crate::fascia::app::{AppMessage, AppState};
    use crate::fascia::cask_scene::{self, PaletteNodeColor};
    use crate::fascia::cask_view::{cask2d_scheme_from_palette, Cask2dViewerState};
    use crate::fascia::explorer::ExplorerAction;
    use crate::fascia::theme::FasciaTheme;
    use crate::fenst::cask::Cask;
    use crate::fenst::cask_scene::CaskScene;
    use std::sync::atomic::AtomicBool;

    let light_theme = FasciaTheme::WindowsLight;
    let dark_theme = FasciaTheme::WindowsDark;
    let light_pal = light_theme.palette();
    let dark_pal = dark_theme.palette();

    // 1. Verify 2D color scheme derivation from theme palettes
    let light_scheme = cask2d_scheme_from_palette(&light_pal);
    let dark_scheme = cask2d_scheme_from_palette(&dark_pal);

    // Light scheme must have light backgrounds and dark text
    jeeves_assert!(ctx, light_scheme.background_root.r > 0.8);
    jeeves_assert!(ctx, light_scheme.background_branch.r > 0.8);
    jeeves_assert!(ctx, light_scheme.text_primary.r < 0.3);

    // Dark scheme must have dark backgrounds and light text
    jeeves_assert!(ctx, dark_scheme.background_root.r < 0.3);
    jeeves_assert!(ctx, dark_scheme.background_branch.r < 0.3);
    jeeves_assert!(ctx, dark_scheme.text_primary.r > 0.8);

    // Depth tinting must not produce dark backgrounds in light mode
    let depth2_light = light_scheme.color_for_depth(2, false);
    jeeves_assert!(ctx, depth2_light.r > 0.7);

    // 2. Verify Cask 2D viewer state palette adherence and reactive update
    let mut viewer = Cask2dViewerState::NewWithPalette(std::path::PathBuf::from("settings://"), light_pal);
    jeeves_assert_eq!(ctx, viewer.dark_theme, false);
    jeeves_assert!(ctx, viewer.layout.is_some());

    viewer.SetPalette(dark_pal);
    jeeves_assert_eq!(ctx, viewer.dark_theme, true);
    jeeves_assert!(ctx, viewer.layout.is_some());

    // 3. Verify Cask 3D palette node colors adhere to theme palette
    let root_light_3d = PaletteNodeColor(1, 0, Some(&light_pal));
    let root_dark_3d = PaletteNodeColor(1, 0, Some(&dark_pal));
    jeeves_assert!(ctx, root_light_3d[0] > 0.8);
    jeeves_assert!(ctx, root_dark_3d[0] < 0.3);

    let module_light_3d = PaletteNodeColor(2, 0, Some(&light_pal));
    let module_dark_3d = PaletteNodeColor(2, 0, Some(&dark_pal));
    jeeves_assert!(ctx, module_light_3d[0] > 0.8);
    jeeves_assert!(ctx, module_dark_3d[0] < 0.3);

    // 4. Verify full 3D Cask mesh generation with palette
    let root = Cask::NewWindow("cask_root")
        .WithChild(Cask::NewWindow("module_a").WithChild(Cask::NewWindow("leaf_a")));
    let scene_light = CaskScene::FromRoot(&root).unwrap();
    let asset_light = cask_scene::BuildWithPalette(scene_light, Some(&light_pal), &AtomicBool::new(false)).unwrap();
    jeeves_assert_eq!(ctx, asset_light.VertexCount(), 24); // 3 cuboids * 8 vertices
    jeeves_assert!(ctx, asset_light.Vertices()[0].Color()[0] > 0.7);

    let scene_dark = CaskScene::FromRoot(&root).unwrap();
    let asset_dark = cask_scene::BuildWithPalette(scene_dark, Some(&dark_pal), &AtomicBool::new(false)).unwrap();
    jeeves_assert_eq!(ctx, asset_dark.VertexCount(), 24);
    jeeves_assert!(ctx, asset_dark.Vertices()[0].Color()[0] < 0.4);

    // 5. Verify AppState theme change updates 2D views and triggers 3D Cask reload
    let mut app = AppState::new();
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenCask2d(std::path::PathBuf::from("settings://"))));
    let _ = app.update(AppMessage::SelectTheme(FasciaTheme::WindowsLight));
    app.Documents().Traverse(|(_, document)| {
        if let crate::fascia::TabDocument::Cask2d(viewer) = document {
            jeeves_assert_eq!(ctx, viewer.dark_theme, false);
        }
    });
    let _ = app.update(AppMessage::SelectTheme(FasciaTheme::WindowsDark));
    app.Documents().Traverse(|(_, document)| {
        if let crate::fascia::TabDocument::Cask2d(viewer) = document {
            jeeves_assert_eq!(ctx, viewer.dark_theme, true);
        }
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchToolControllerHeadlessFsmAndSnapping, |ctx| {
    use crate::fascia::sketch_tool::{
        KeyModifiers, PointerButton, SketchInputEvent, SketchToolController, SketchToolKind,
    };
    use crate::fenst::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    let mut ctrl = SketchToolController::New();
    ctrl.SetTool(SketchToolKind::Line);

    // 1. Line creation gesture
    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::PointerDown {
            pos:       SketchPoint::New(0.0, 0.0),
            button:    PointerButton::Left,
            modifiers: KeyModifiers::default(),
        },
    );
    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::PointerMove {
            pos:       SketchPoint::New(100.0, 0.0),
            modifiers: KeyModifiers::default(),
        },
    );
    jeeves_assert!(ctx, ctrl.DraftGeometry().is_some());

    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::PointerUp {
            pos:       SketchPoint::New(100.0, 0.0),
            button:    PointerButton::Left,
            modifiers: KeyModifiers::default(),
        },
    );
    let patch = ctrl.TakeCommittedPatch().expect("committed line patch");
    jeeves_assert_eq!(ctx, patch.Added().Len(), 1);

    // 2. Commit to doc and verify snapping hysteresis
    let added_ent = patch.Added().Get(0).unwrap().clone();
    let ent_id = added_ent.Id();
    doc.InsertEntity(added_ent);

    // Acquire snap within 8px
    let snapped = ctrl.EvaluateSnap(&doc, SketchPoint::New(5.0, 0.0));
    jeeves_assert_eq!(ctx, snapped._X, 0.0);
    jeeves_assert!(ctx, ctrl.ActiveSnap().is_some());

    // Retain snap via hysteresis at 10px (< 12px release threshold)
    let snapped2 = ctrl.EvaluateSnap(&doc, SketchPoint::New(10.0, 0.0));
    jeeves_assert_eq!(ctx, snapped2._X, 0.0);

    // Release snap when exceeding 12px
    let snapped3 = ctrl.EvaluateSnap(&doc, SketchPoint::New(15.0, 0.0));
    jeeves_assert_eq!(ctx, snapped3._X, 15.0);
    jeeves_assert!(ctx, ctrl.ActiveSnap().is_none());

    // 3. Selection & Grip reshaping
    ctrl.SetTool(SketchToolKind::Select);
    ctrl.SetSelectedEntityId(ent_id);
    let grips = ctrl.ActiveGrips(&doc);
    jeeves_assert_eq!(ctx, grips.Len(), 3); // Start, End, Midpoint

    // Drag End grip from (100, 0) to (120, 20)
    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::PointerDown {
            pos:       SketchPoint::New(100.0, 0.0),
            button:    PointerButton::Left,
            modifiers: KeyModifiers::default(),
        },
    );
    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::PointerMove {
            pos:       SketchPoint::New(120.0, 20.0),
            modifiers: KeyModifiers::default(),
        },
    );
    jeeves_assert!(ctx, ctrl.DraftGeometry().is_some());

    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::PointerUp {
            pos:       SketchPoint::New(120.0, 20.0),
            button:    PointerButton::Left,
            modifiers: KeyModifiers::default(),
        },
    );
    let reshape_patch = ctrl.TakeCommittedPatch().expect("committed reshape patch");
    jeeves_assert_eq!(ctx, reshape_patch.Replaced().Len(), 1);

    // 4. Cancellation resets draft
    ctrl.SetTool(SketchToolKind::Circle);
    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::PointerDown {
            pos:       SketchPoint::New(50.0, 50.0),
            button:    PointerButton::Left,
            modifiers: KeyModifiers::default(),
        },
    );
    jeeves_assert!(ctx, ctrl.DraftGeometry().is_some());

    ctrl.ProcessEvent(
        &doc,
        SketchInputEvent::KeyDown {
            key_escape: true,
            key_enter:  false,
            key_delete: false,
            modifiers:  KeyModifiers::default(),
        },
    );
    jeeves_assert!(ctx, ctrl.DraftGeometry().is_none());
    jeeves_assert!(ctx, ctrl.TakeCommittedPatch().is_none());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, NativeSketchDrawingSaveRestoreAndClose, |ctx| {
    use crate::fascia::app::{AppMessage, AppState, SketchCloseDecision};
    use crate::fascia::sketch_canvas::SketchCanvasAction;
    use crate::fascia::sketch_tool::{
        KeyModifiers, PointerButton, SketchInputEvent, SketchToolKind,
    };
    use crate::fascia::sketch_view::{SketchViewAction, SketchViewerState};
    use crate::fenst::sketch::{SketchPoint, SketchPrimitive};
    use crate::fleck::sketch_flux::SketchFlux;
    use crate::silo::{Arr, IArr, USeg};

    // Handle the canvas click
    fn Click(viewer: &mut SketchViewerState, point: SketchPoint)
    {
        viewer.ProcessAction(SketchViewAction::CanvasAction(SketchCanvasAction::Input(SketchInputEvent::PointerDown { pos: point, button: PointerButton::Left, modifiers: KeyModifiers::default() })));
        viewer.ProcessAction(SketchViewAction::CanvasAction(SketchCanvasAction::Input(SketchInputEvent::PointerUp { pos: point, button: PointerButton::Left, modifiers: KeyModifiers::default() })));
    }

    // Draw the current canvas contents
    fn Draw(viewer: &mut SketchViewerState, tool: SketchToolKind, points: Arr<'_, SketchPoint>)
    {
        viewer.ProcessAction(SketchViewAction::SetTool(tool));
        points.Traverse(|point| {
            viewer.ProcessAction(SketchViewAction::CanvasAction(SketchCanvasAction::Input(SketchInputEvent::PointerMove { pos: *point, modifiers: KeyModifiers::default() })));
            Click(viewer, *point);
        });
    }
    let mut app = AppState::new();
    let _ = app.update(AppMessage::NewSketch);
    let id = app.tab_manager.active_tab().unwrap().id;
    let binaryPath =
        std::env::temp_dir().join(format!("trellis-ui-sketch-{}.flx", std::process::id()));
    let textPath = binaryPath.with_extension("tflx");
    {
        let viewer = app.SketchMut(id).unwrap();
        Draw(viewer,
             SketchToolKind::Line,
             crate::Buff![SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0)].Arr());
        Draw(viewer,
             SketchToolKind::Circle,
             crate::Buff![SketchPoint::New(300.0, 0.0), SketchPoint::New(350.0, 0.0)].Arr());
        Draw(viewer,
             SketchToolKind::Arc,
             crate::Buff![SketchPoint::New(600.0, 0.0),
                          SketchPoint::New(650.0, 0.0),
                          SketchPoint::New(600.0, 50.0)].Arr());
        Draw(viewer,
             SketchToolKind::Ellipse,
             crate::Buff![SketchPoint::New(800.0, 0.0),
                          SketchPoint::New(850.0, 0.0),
                          SketchPoint::New(800.0, 30.0)].Arr());
        Draw(viewer,
             SketchToolKind::EllipticalArc,
             crate::Buff![SketchPoint::New(1000.0, 0.0),
                          SketchPoint::New(1050.0, 0.0),
                          SketchPoint::New(1000.0, 30.0)].Arr());
        Draw(viewer,
             SketchToolKind::Polyline,
             crate::Buff![SketchPoint::New(0.0, 200.0),
                          SketchPoint::New(100.0, 200.0),
                          SketchPoint::New(100.0, 300.0)].Arr());
        viewer.ProcessAction(SketchViewAction::CanvasAction(SketchCanvasAction::Input(SketchInputEvent::KeyDown { key_escape: false, key_enter: true, key_delete: false, modifiers: KeyModifiers::default() })));
        jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 6);
        jeeves_assert_eq!(ctx, viewer.doc.PointArena().Size(), 3);
        let ellipseId = viewer.doc.Entities()[4].Id();
        viewer.tool_ctrl.SetSelectedEntityId(ellipseId);
        viewer.ProcessAction(SketchViewAction::ArcStart("20.125".into()));
        viewer.ProcessAction(SketchViewAction::ArcSweep("-135.25".into()));
        viewer.ProcessAction(SketchViewAction::ApplyArc);
        if let SketchPrimitive::Ellipse(ellipse) =
            viewer.doc.FindEntity(ellipseId).unwrap().Primitive()
        {
            jeeves_assert_eq!(ctx, ellipse._SweepAngle, (-135.25f64).to_radians());
        } else {
            panic!("expected elliptical arc");
        }
        viewer.SaveToFile(&binaryPath).unwrap();
        viewer.SaveToFile(&textPath).unwrap();
        jeeves_assert!(ctx, !viewer.IsDirty());
        let palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
        USeg::FromLen(2).Traverse(|i| {
                            let path = if i == 0 { &binaryPath } else { &textPath };
                            let mut restored =
                                SketchViewerState::FromFile(path.clone(), palette).unwrap();
                            jeeves_assert_eq!(ctx,
                                              SketchFlux::Payload(&viewer.doc),
                                              SketchFlux::Payload(&restored.doc));
                            jeeves_assert_eq!(ctx, restored.doc.Revision(), viewer.doc.Revision());
                            jeeves_assert!(ctx, !restored.IsDirty());
                            Draw(&mut restored,
                                 SketchToolKind::Line,
                                 crate::Buff![SketchPoint::New(1200.0, 0.0),
                                              SketchPoint::New(1300.0, 0.0)].Arr());
                            jeeves_assert_eq!(ctx, restored.doc.EntityCount(), 7);
                            restored.Undo();
                            jeeves_assert_eq!(ctx, restored.doc.EntityCount(), 6);
                            jeeves_assert!(ctx, !restored.IsDirty());
                        });
        viewer.ProcessAction(SketchViewAction::SetTool(SketchToolKind::Select));
        viewer.ProcessAction(SketchViewAction::DeleteSelected);
        jeeves_assert!(ctx, viewer.IsDirty());

        // Restoring must preserve edits until explicitly confirmed.
        viewer.ProcessAction(SketchViewAction::Restore);
        jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 5);
        viewer.ProcessAction(SketchViewAction::CancelRestore);
        jeeves_assert!(ctx, viewer.IsDirty());
        viewer.ProcessAction(SketchViewAction::Restore);
        viewer.ProcessAction(SketchViewAction::ConfirmRestore);
        jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 6);
        jeeves_assert!(ctx, !viewer.IsDirty());

        // Test SaveFormat to binary .flx and text .tflx
        viewer.ProcessAction(SketchViewAction::SaveFormat(crate::flux::FluxFileFormat::Binary));
        jeeves_assert!(ctx, !viewer.IsDirty());
        jeeves_assert!(ctx, binaryPath.exists());

        viewer.ProcessAction(SketchViewAction::SaveFormat(crate::flux::FluxFileFormat::Text));
        jeeves_assert!(ctx, !viewer.IsDirty());
        jeeves_assert!(ctx, textPath.exists());

        // Test grips on Elliptical Arc
        viewer.tool_ctrl.SetSelectedEntityId(ellipseId);
        let ell_grips = viewer.tool_ctrl.ActiveGrips(&viewer.doc);
        jeeves_assert!(ctx, ell_grips.Len() >= 5); // Center, Major, Minor, ArcStart, ArcEnd

        viewer.ProcessAction(SketchViewAction::DeleteSelected);
        jeeves_assert!(ctx, viewer.IsDirty());
    }
    let count = app.tab_manager.tabs().Size();
    let _ = app.update(AppMessage::CloseActiveTab);
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Size(), count);
    let _ = app.update(AppMessage::ResolveSketchClose(SketchCloseDecision::Cancel));
    jeeves_assert!(ctx, app.Sketch(id).is_some());
    let _ = app.update(AppMessage::CloseActiveTab);
    let _ = app.update(AppMessage::ResolveSketchClose(SketchCloseDecision::Discard));
    jeeves_assert!(ctx, app.Sketch(id).is_none());
    let _ = app.update(AppMessage::OpenFile(binaryPath.clone()));
    jeeves_assert_eq!(ctx, app.SketchCount(), 1);
    let invalidPath =
        binaryPath.with_file_name(format!("trellis-invalid-ui-{}.flx", std::process::id()));
    std::fs::write(&invalidPath, "invalid file").unwrap();
    let _ = app.update(AppMessage::OpenFile(invalidPath.clone()));
    jeeves_assert_eq!(ctx, app.SketchCount(), 1);
    jeeves_assert!(ctx, app.status_info.message.contains("Could not open"));
    std::fs::remove_file(binaryPath).unwrap();
    std::fs::remove_file(textPath).unwrap();
    std::fs::remove_file(invalidPath).unwrap();
});

jeeves_test!(Fascia, SketchViewerTabLifecycleAndSerialization, |ctx| {
    use crate::fascia::app::{AppMessage, AppState};
    use crate::fascia::sketch_tool::SketchToolKind;
    use crate::fascia::sketch_view::{SketchViewAction, SketchViewerState};
    use crate::fascia::tabs::TabKind;
    use crate::fenst::sketch::SketchPoint;
    use std::path::PathBuf;

    // 1. Create a SketchViewerState with entities
    let palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    let mut viewer = SketchViewerState::New(
        Some(PathBuf::from("test_sketch.flx")),
        "TestSketch".to_string(),
        palette,
    );
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 0);
    jeeves_assert!(ctx, !viewer.IsDirty());

    // Add entities directly to doc
    let p1 = SketchPoint::New(0.0, 0.0);
    let p2 = SketchPoint::New(80.0, 0.0);
    let line_id = viewer.doc.AddLine(p1, p2).expect("add line");
    let circ_id = viewer.doc.AddCircle(SketchPoint::New(40.0, 40.0), 20.0).expect("add circle");
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 2);

    // 2. Test FitAll and ResetView
    viewer.ProcessAction(SketchViewAction::FitAll);
    jeeves_assert!(ctx, viewer.zoom > 0.0);
    viewer.ProcessAction(SketchViewAction::ResetView);
    jeeves_assert_eq!(ctx, viewer.zoom, 1.0);

    // 3. Test SVG export
    let svg = viewer.ExportSvgString();
    jeeves_assert!(ctx, svg.contains("<svg"));
    jeeves_assert!(ctx, svg.contains("<line"));
    jeeves_assert!(ctx, svg.contains("<circle"));

    // 4. Test Save to temporary file and reload
    let tmp_dir = std::env::temp_dir();
    let file_path = tmp_dir.join(format!("trellis_test_output_{}.flx", std::process::id()));
    let save_res = viewer.SaveToFile(&file_path);
    jeeves_assert!(ctx, save_res.is_ok());
    jeeves_assert!(ctx, !viewer.IsDirty());

    let loaded = SketchViewerState::FromFile(file_path.clone(), palette).expect("load sketch");
    jeeves_assert_eq!(ctx, loaded.doc.EntityCount(), 2);
    jeeves_assert!(ctx, loaded.doc.FindEntity(line_id).is_some());
    jeeves_assert!(ctx, loaded.doc.FindEntity(circ_id).is_some());

    // Clean up temp file
    let _ = std::fs::remove_file(file_path);

    // 5. Test AppState tab opening & message routing
    let mut app = AppState::new();
    let (idx, _is_new, tab_id) = app.tab_manager.open_sketch(None, "New Sketch".to_string());
    let sketch_viewer = SketchViewerState::New(None, "New Sketch".to_string(), app.palette());
    app.SetDocument(tab_id, crate::fascia::TabDocument::Sketch(Box::new(sketch_viewer))).unwrap();

    jeeves_assert!(ctx, app.tab_manager.active_tab().is_some());
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::SketchViewer);

    // Route a tool switch action
    let _ = app.update(AppMessage::Sketch(tab_id, SketchViewAction::SetTool(SketchToolKind::Circle)));
    jeeves_assert_eq!(ctx, app.Sketch(tab_id).unwrap().tool_ctrl.Tool(), SketchToolKind::Circle);

    // Close tab cleanly
    app.close_tab_internal(idx);
    jeeves_assert_eq!(ctx, app.SketchCount(), 0);
});

jeeves_test!(Fascia, SketchInspectorNavigationAndPropertiesEditing, |ctx| {
    use crate::fascia::sketch_inspector::{InspectorPanelTab, SketchInspectorAction};
    use crate::fascia::sketch_view::{SketchViewAction, SketchViewerState};
    use crate::fenst::sketch::{SketchPoint, SketchPrimitive};

    let palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    let mut viewer = SketchViewerState::New(None, "InspectorTest".to_string(), palette);

    // Initial state
    jeeves_assert!(ctx, viewer.inspector.ShowPanel());
    viewer.ProcessAction(SketchViewAction::TogglePanel);
    jeeves_assert!(ctx, !viewer.inspector.ShowPanel());
    viewer.ProcessAction(SketchViewAction::TogglePanel);
    jeeves_assert!(ctx, viewer.inspector.ShowPanel());

    // Navigation and tabs
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::SelectTab(InspectorPanelTab::Inspector)));
    jeeves_assert_eq!(ctx, viewer.inspector.ActiveTab(), InspectorPanelTab::Inspector);
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::SelectTab(InspectorPanelTab::Tree)));
    jeeves_assert_eq!(ctx, viewer.inspector.ActiveTab(), InspectorPanelTab::Tree);

    // Add Line, Circle, Arc, Ellipse
    let line_id = viewer.doc.AddLine(SketchPoint::New(10.0, 20.0), SketchPoint::New(50.0, 60.0)).expect("line");
    let circ_id = viewer.doc.AddCircle(SketchPoint::New(100.0, 100.0), 25.0).expect("circle");
    let arc_id = viewer.doc.AddArc(SketchPoint::New(200.0, 200.0), 30.0, 0.0, std::f64::consts::PI).expect("arc");
    let _ell_id = viewer.doc.AddEllipse(SketchPoint::New(300.0, 300.0), 50.0, 25.0, 0.0).expect("ellipse");

    // Select Line and verify inspector fields
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::SelectEntity(line_id)));
    jeeves_assert_eq!(ctx, viewer.tool_ctrl.SelectedEntityId(), line_id);
    jeeves_assert_eq!(ctx, viewer.inspector.Field(0), "10");
    jeeves_assert_eq!(ctx, viewer.inspector.Field(1), "20");
    jeeves_assert_eq!(ctx, viewer.inspector.Field(2), "50");
    jeeves_assert_eq!(ctx, viewer.inspector.Field(3), "60");

    // Edit Line end points via inspector
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::FieldInput { index: 2, value: "80.0".to_string() }));
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::FieldInput { index: 3, value: "90.0".to_string() }));
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ApplyFieldEdits));

    if let Some(ent) = viewer.doc.FindEntity(line_id) {
        if let SketchPrimitive::Line(l) = ent.Primitive() {
            jeeves_assert_eq!(ctx, l._End._X, 80.0);
            jeeves_assert_eq!(ctx, l._End._Y, 90.0);
        } else {
            jeeves_assert!(ctx, false);
        }
    }

    // Verify Undo/Redo of inspector edit
    viewer.Undo();
    if let Some(ent) = viewer.doc.FindEntity(line_id)
        && let SketchPrimitive::Line(l) = ent.Primitive()
    {
        jeeves_assert_eq!(ctx, l._End._X, 50.0);
    }
    viewer.Redo();
    if let Some(ent) = viewer.doc.FindEntity(line_id)
        && let SketchPrimitive::Line(l) = ent.Primitive()
    {
        jeeves_assert_eq!(ctx, l._End._X, 80.0);
    }

    // Select Circle and edit radius
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::SelectEntity(circ_id)));
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::FieldInput { index: 2, value: "45.0".to_string() }));
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ApplyFieldEdits));
    if let Some(ent) = viewer.doc.FindEntity(circ_id)
        && let SketchPrimitive::Circle(c) = ent.Primitive()
    {
        jeeves_assert_eq!(ctx, c._Radius, 45.0);
    }

    // Select Arc and edit sweep
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::SelectEntity(arc_id)));
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::FieldInput { index: 4, value: "90.0".to_string() }));
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ApplyFieldEdits));
    if let Some(ent) = viewer.doc.FindEntity(arc_id)
        && let SketchPrimitive::Arc(a) = ent.Primitive()
    {
        jeeves_assert!(ctx, (a._SweepAngle - std::f64::consts::FRAC_PI_2).abs() < 1e-4);
    }

    // Construction toggle
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ToggleEntityConstruction(line_id)));
    jeeves_assert!(ctx, viewer.doc.FindEntity(line_id).unwrap().IsConstruction());
    viewer.Undo();
    jeeves_assert!(ctx, !viewer.doc.FindEntity(line_id).unwrap().IsConstruction());
});

jeeves_test!(Fascia, SketchInspectorDuplicationDeletionAndExplorerTree, |ctx| {
    use crate::fascia::sketch_inspector::SketchInspectorAction;
    use crate::fascia::sketch_view::{view_sketch_tab, SketchViewAction, SketchViewerState};
    use crate::fascia::tabs::TabId;
    use crate::fenst::sketch::{SketchPoint, SketchPrimitive};
    use crate::fenst::sketch_xplr::SketchXplr;
    use crate::silo::IArr;

    let palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    let mut viewer = SketchViewerState::New(None, "XplrTest".to_string(), palette);

    let circ_id = viewer.doc.AddCircle(SketchPoint::New(50.0, 50.0), 20.0).expect("circ");
    let count_before = viewer.doc.EntityCount();

    // Duplicate circle
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::DuplicateEntity(circ_id)));
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), count_before + 1);
    let dup_id = viewer.tool_ctrl.SelectedEntityId();
    jeeves_assert!(ctx, dup_id != circ_id);
    if let Some(ent) = viewer.doc.FindEntity(dup_id)
        && let SketchPrimitive::Circle(c) = ent.Primitive()
    {
        jeeves_assert_eq!(ctx, c._Center._X, 60.0);
        jeeves_assert_eq!(ctx, c._Radius, 20.0);
    }

    // Delete duplicated entity
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::DeleteEntity(dup_id)));
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), count_before);
    jeeves_assert!(ctx, viewer.doc.FindEntity(dup_id).is_none());

    // Layer toggles
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ToggleLayerVisible(0)));
    jeeves_assert!(ctx, !viewer.doc.Layers().Arr().Get(0).unwrap().IsVisible());
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ToggleLayerLocked(0)));
    jeeves_assert!(ctx, viewer.doc.Layers().Arr().Get(0).unwrap().IsLocked());
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ToggleLayerConstruction(0)));
    jeeves_assert!(ctx, viewer.doc.Layers().Arr().Get(0).unwrap().IsConstruction());

    // Explorer tree projection via SketchXplr
    let xplr = SketchXplr::FromDocument(&viewer.doc, "SketchDoc", "sketch://test");
    jeeves_assert_eq!(ctx, xplr.LayerCount(), 1);
    jeeves_assert_eq!(ctx, xplr.EntityCount(), 1);

    // Verify UI view function renders without panic
    let tab_id = TabId(1);
    let element = view_sketch_tab(tab_id, &viewer, palette, |_| ());
    drop(element);
    viewer.inspector.SetShowPanel(false);
    let element_closed = view_sketch_tab(tab_id, &viewer, palette, |_| ());
    drop(element_closed);
});

//-------------------------------------------------------------------------------------------------
// 3D Workplane, Wireframe Projection, and Solid Extrusion Viewport Integration
jeeves_test!(Fascia, SketchEditsPreserveUnchangedPrecision, |ctx| {
    use crate::fascia::sketch_inspector::SketchInspectorAction;
    use crate::fascia::sketch_view::SketchViewerState;
    use crate::fenst::sketch::{SketchPoint, SketchPrimitive};

    let mut viewer =
        SketchViewerState::New(None, "Precision".into(), FasciaTheme::WindowsDark.palette());
    let start = SketchPoint::New(10.1234567890123, 20.9876543210987);
    let id = viewer.doc
                   .AddLine(start, SketchPoint::New(50.0, 60.0))
                   .unwrap();
    viewer.ProcessInspectorAction(SketchInspectorAction::SelectEntity(id));
    viewer.ProcessInspectorAction(SketchInspectorAction::FieldInput { index: 2,
                                                                      value: "80".into(), });
    viewer.ApplyInspectorEdits();
    if let SketchPrimitive::Line(line) = viewer.doc.FindEntity(id).unwrap().Primitive() {
        jeeves_assert_eq!(ctx, line._Start, start);
        jeeves_assert_eq!(ctx, line._End._X, 80.0);
    }
    let arcId = viewer.doc
                      .AddArc(start, 50.0, 0.1234567890123, -1.234567890123)
                      .unwrap();
    let original = *viewer.doc.FindEntity(arcId).unwrap().Primitive();
    viewer.ProcessInspectorAction(SketchInspectorAction::SelectEntity(arcId));
    let revision = viewer.doc.Revision();
    viewer.ApplyInspectorEdits();
    jeeves_assert_eq!(ctx, viewer.doc.Revision(), revision);
    viewer.ProcessInspectorAction(SketchInspectorAction::FieldInput { index: 2,
                                                                      value: "75".into(), });
    viewer.ApplyInspectorEdits();
    if let (SketchPrimitive::Arc(old), SketchPrimitive::Arc(new)) =
        (original, viewer.doc.FindEntity(arcId).unwrap().Primitive())
    {
        jeeves_assert_eq!(ctx, new._Center, old._Center);
        jeeves_assert_eq!(ctx, new._StartAngle.to_bits(), old._StartAngle.to_bits());
        jeeves_assert_eq!(ctx, new._SweepAngle.to_bits(), old._SweepAngle.to_bits());
        jeeves_assert_eq!(ctx, new._Radius, 75.0);
    }
    viewer.ProcessInspectorAction(SketchInspectorAction::FieldInput { index: 2,
                                                                      value: "NaN".into(), });
    let revision = viewer.doc.Revision();
    viewer.ApplyInspectorEdits();
    jeeves_assert_eq!(ctx, viewer.doc.Revision(), revision);
});

jeeves_test!(Fascia, SketchLayerProtectionAndSelectionHistory, |ctx| {
    use crate::fascia::sketch_canvas::SketchCanvasAction;
    use crate::fascia::sketch_inspector::SketchInspectorAction;
    use crate::fascia::sketch_tool::{
        KeyModifiers, PointerButton, SketchInputEvent, SketchToolKind,
    };
    use crate::fascia::sketch_view::{SketchViewAction, SketchViewerState};
    use crate::fenst::sketch::SketchPoint;

    let mut viewer =
        SketchViewerState::New(None, "Layers".into(), FasciaTheme::WindowsLight.palette());
    let id = viewer.doc
                   .AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0))
                   .unwrap();
    viewer.ProcessInspectorAction(SketchInspectorAction::SelectEntity(id));
    viewer.ProcessInspectorAction(SketchInspectorAction::ToggleLayerLocked(0));
    jeeves_assert_eq!(ctx, viewer.tool_ctrl.SelectedEntityId(), u32::MAX);
    viewer.ProcessInspectorAction(SketchInspectorAction::DeleteEntity(id));
    viewer.DuplicateEntity(id);
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 1);
    viewer.tool_ctrl.SetSelectedEntityId(id);
    jeeves_assert!(ctx, viewer.tool_ctrl.ActiveGrips(&viewer.doc).IsEmpty());
    viewer.ProcessAction(SketchViewAction::SetTool(SketchToolKind::Line));
    viewer.ProcessAction(SketchViewAction::CanvasAction(SketchCanvasAction::Input(SketchInputEvent::PointerDown {
        pos: SketchPoint::New(200.0, 0.0), button: PointerButton::Left, modifiers: KeyModifiers::default(),
    })));
    jeeves_assert!(ctx, viewer.tool_ctrl.DraftGeometry().is_none());
    viewer.ProcessInspectorAction(SketchInspectorAction::ToggleLayerLocked(0));
    viewer.ProcessInspectorAction(SketchInspectorAction::ToggleLayerVisible(0));
    jeeves_assert_eq!(ctx,
                      viewer.tool_ctrl
                            .HitTestEntity(&viewer.doc, SketchPoint::New(50.0, 0.0), 8.0),
                      u32::MAX);
    viewer.ProcessInspectorAction(SketchInspectorAction::ToggleLayerVisible(0));
    viewer.DuplicateEntity(id);
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 2);
    viewer.Undo();
    jeeves_assert_eq!(ctx, viewer.tool_ctrl.SelectedEntityId(), u32::MAX);
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 1);
});

jeeves_test!(
             Fascia,
             SketchShiftConstraintMatchesCommittedEndpoint,
             |ctx| {
                 use crate::fascia::sketch_tool::{
                     DraftPrimitive, KeyModifiers, PointerButton, SketchInputEvent,
                     SketchToolController, SketchToolKind,
                 };
                 use crate::fenst::sketch::{SketchDocument, SketchPoint, SketchPrimitive};
                 use crate::silo::IArr;

                 crate::Buff![false, true].Arr().Traverse(|clickClick| {
        let doc = SketchDocument::New();
        let mut ctrl = SketchToolController::New();
        ctrl.SetTool(SketchToolKind::Line);
        let modifiers = KeyModifiers::New(true, false, false);
        let start = SketchPoint::New(0.0, 0.0);
        let end = SketchPoint::New(100.0, 21.0);
        ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown { pos: start, button: PointerButton::Left, modifiers });
        if *clickClick {
            ctrl.ProcessEvent(&doc, SketchInputEvent::PointerUp { pos: start, button: PointerButton::Left, modifiers });
        }
        ctrl.ProcessEvent(&doc, SketchInputEvent::PointerMove { pos: end, modifiers });
        let previewEnd = match ctrl.DraftGeometry().unwrap().primitive.as_ref().unwrap() {
            DraftPrimitive::Line { end, .. } => *end,
            _ => panic!("line preview expected"),
        };
        let event = if *clickClick {
            SketchInputEvent::PointerDown { pos: end, button: PointerButton::Left, modifiers }
        } else {
            SketchInputEvent::PointerUp { pos: end, button: PointerButton::Left, modifiers }
        };
        ctrl.ProcessEvent(&doc, event);
        let patch = ctrl.TakeCommittedPatch().unwrap();
        if let SketchPrimitive::Line(line) = patch.Added()[0].Primitive() {
            jeeves_assert_eq!(ctx, line._End, previewEnd);
            jeeves_assert!(ctx, (line._End._Y.atan2(line._End._X).to_degrees() - 15.0).abs() < 1e-10);
        }
    });
             }
);

jeeves_test!(Fascia,
             SketchNavigationAndExtrusionRejectInvalidInput,
             |ctx| {
                 use crate::fascia::app::{AppMessage, AppState};
                 use crate::fascia::sketch_inspector::SketchInspectorAction;
                 use crate::fascia::sketch_view::{SketchViewAction, SketchViewerState};
                 use crate::fenst::sketch::SketchPoint;

                 let mut viewer = SketchViewerState::New(None,
                                                         "Navigation".into(),
                                                         FasciaTheme::WindowsDark.palette());
                 let pan = viewer.pan;
                 viewer.ProcessAction(SketchViewAction::Zoom(f32::NAN, None));
                 viewer.ProcessAction(SketchViewAction::Zoom(-1.0, None));
                 viewer.ProcessAction(SketchViewAction::Pan(f32::INFINITY, 0.0));
                 jeeves_assert_eq!(ctx, viewer.zoom, 1.0);
                 jeeves_assert_eq!(ctx, viewer.pan, pan);
                 let focal = iced::Point::new(123.0, 87.0);
                 let model = viewer.ScreenToModel(focal);
                 viewer.ProcessAction(SketchViewAction::Zoom(2.0, Some([focal.x, focal.y])));
                 jeeves_assert_eq!(ctx, viewer.ScreenToModel(focal), model);
                 viewer.ProcessAction(SketchViewAction::ExtrudeDepthInput("invalid".into()));
                 jeeves_assert!(ctx, viewer.ExtrudeDepth().is_err());
                 viewer.ProcessAction(SketchViewAction::ExtrudeDepthInput("NaN".into()));
                 jeeves_assert!(ctx, viewer.ExtrudeDepth().is_err());
                 viewer.ProcessAction(SketchViewAction::ExtrudeDepthInput(" -5 ".into()));
                 jeeves_assert_eq!(ctx, viewer.ExtrudeDepth().unwrap(), -5.0);

                 let mut app = AppState::default();
                 let _ = app.update(AppMessage::NewSketch);
                 let id = app.tab_manager.active_tab().unwrap().id;
                 let viewer = app.SketchMut(id).unwrap();
                 viewer.doc
                       .AddCircle(SketchPoint::New(0.0, 0.0), 20.0)
                       .unwrap();
                 viewer.ProcessAction(SketchViewAction::ExtrudeDepthInput("invalid".into()));
                 let count = app.tab_manager.tabs().Size();
                 let _ = app.update(AppMessage::Sketch(id, SketchViewAction::InspectorAction(SketchInspectorAction::Extrude3d)));
                 jeeves_assert_eq!(ctx, app.tab_manager.tabs().Size(), count);
                 jeeves_assert!(ctx,
                                app.Sketch(id)
                                   .unwrap()
                                   .status_message
                                   .is_some());
             });

jeeves_test!( Fascia, RoadFlowViewerAndHost, |ctx| {
    use crate::fascia::sketch_view::{ RoadAction, SketchViewAction, SketchViewerState, view_sketch_tab };
    use crate::fascia::tabs::TabId;
    use crate::fenst::host::{ HeadlessHost, HostRequest, HostResponse };
    use crate::fleck::SketchPoint as P;
    use crate::traffic::{ GatePlan, RoadInput };
    use iced::advanced::renderer::{ Headless, Renderer };
    use iced::advanced::{ layout, widget::Tree };

    let     palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    let mut view = SketchViewerState::New( None, "Gate".into(), palette);
    let     id = view.doc.AddLine( P::ORIGIN, P::New( 20_000.0, 0.0)).unwrap();
    view.tool_ctrl.SetSelectedEntityId( id);
    view.FitAll();
    let     input = RoadInput::FromSketch( &view.doc, id, GatePlan::default()).unwrap();
    let     revision = input.revision;
    let mut host = HeadlessHost::New();
    let     HostResponse::Road( reference) = host.Handle( HostRequest::RunRoad( input)) else {
        panic!( "Expected a headless road trace");
    };
    let     send = |view: &mut SketchViewerState, a| view.ProcessAction( SketchViewAction::Road( a));
    send( &mut view, RoadAction::Run);
    jeeves_assert_eq!( ctx, view.RoadResult(), Some( &reference));
    send( &mut view, RoadAction::Second( 2));
    view.ProcessAction( SketchViewAction::Zoom( 1.2, None));
    view.ProcessAction( SketchViewAction::Pan( 4.0, 2.0));
    {
        let     size = iced::Size::new( 1100.0, 760.0);
        let mut renderer = iced::futures::executor::block_on(
            iced::Renderer::new( iced::Font::DEFAULT, iced::Pixels( 14.0), Some( "tiny-skia"))).unwrap();
        let mut editor = view_sketch_tab( TabId( 1), &view, palette, |a| a);
        let mut tree = Tree::new( editor.as_widget());
        let     node = editor.as_widget_mut().layout( &mut tree, &renderer,
                                                      &layout::Limits::new( iced::Size::ZERO, size));
        let     bounds = iced::Rectangle::with_size( size);
        renderer.reset( bounds);
        editor.as_widget().draw( &tree, &mut renderer, &iced::Theme::Dark,
            &iced::advanced::renderer::Style { text_color: palette.text_primary },
            iced::advanced::Layout::new( &node), iced::mouse::Cursor::Unavailable, &bounds);
        jeeves_assert_eq!( ctx, node.bounds().size(), size);
    }
    send( &mut view, RoadAction::Replay);
    send( &mut view, RoadAction::Space( "0".into()));
    send( &mut view, RoadAction::Run);
    jeeves_assert_eq!( ctx, view.RoadResult(), Some( &reference));
    jeeves_assert_eq!( ctx, view.doc.Revision(), revision);
    jeeves_assert!( ctx, !view.CanUndo());
    send( &mut view, RoadAction::Space( "5".into()));
    send( &mut view, RoadAction::GateA( "0".into()));
    send( &mut view, RoadAction::Run);
    jeeves_assert_eq!( ctx, view.RoadResult().unwrap().Samples()[4].gates[0].outside, 4);
    view.doc.RemoveEntity( id).unwrap();
    send( &mut view, RoadAction::Run);
    jeeves_assert_eq!( ctx, view.RoadResult().unwrap().Input().revision, revision);
    send( &mut view, RoadAction::Close);
    jeeves_assert!( ctx, view.RoadResult().is_none());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, RoadFlowRecordingInWorkbench, |ctx| {
    use crate::fascia::output::JobStatus;
    use crate::fascia::sketch_view::{ RoadAction, SketchViewAction };
    use crate::fleck::SketchPoint as P;
    use crate::traffic::RoadRun;

    let     name = crate::flux::FluxFile::NewId().unwrap();
    let     path = std::env::temp_dir().join( format!( "road-{name}.tflx"));
    let mut app = AppState::default();
    let _ = app.update( AppMessage::NewSketch);
    let     tab = app.tab_manager.active_tab().unwrap().id;
    let     view = app.SketchMut( tab).unwrap();
    let     road = view.doc.AddLine( P::ORIGIN, P::New( 20_000.0, 0.0)).unwrap();
    let     revision = view.doc.Revision();
    view.tool_ctrl.SetSelectedEntityId( road);
    let     send = |app: &mut AppState, action| {
        let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::Road( action)));
    };
    let     finish = |app: &mut AppState| {
        let     job = app.output.ActiveJob().unwrap().id;
        DrainHeistJob( app, job);
        !matches!( app.output.GetJob( job).unwrap().status, JobStatus::Failed { .. })
    };
    send( &mut app, RoadAction::Run);
    send( &mut app, RoadAction::Duration( RoadRun::MAX_SECONDS.to_string()));
    send( &mut app, RoadAction::Run);
    let     reference = app.Sketch( tab).unwrap().RoadResult().unwrap().clone();
    send( &mut app, RoadAction::FilePath( path.to_string_lossy().into_owned()));
    send( &mut app, RoadAction::Save);
    jeeves_assert!( ctx, finish( &mut app));
    jeeves_assert_eq!( ctx, RoadRun::Open( &path).unwrap(), reference);
    send( &mut app, RoadAction::GateA( "0".into()));
    send( &mut app, RoadAction::Run);
    send( &mut app, RoadAction::Save);
    jeeves_assert!( ctx, !finish( &mut app));
    jeeves_assert_eq!( ctx, RoadRun::Open( &path).unwrap(), reference);

    // A pending read must not replace newer edits, even if the worker finished first.
    send( &mut app, RoadAction::Load);
    send( &mut app, RoadAction::GateB( "7".into()));
    jeeves_assert!( ctx, !finish( &mut app));
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().RoadResult().unwrap().Input().plan.gates_per_second[0], 0);
    send( &mut app, RoadAction::Load);
    jeeves_assert!( ctx, finish( &mut app));
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().RoadResult(), Some( &reference));
    std::fs::write( &path, b"invalid recording").unwrap();
    send( &mut app, RoadAction::Load);
    jeeves_assert!( ctx, !finish( &mut app));
    std::fs::remove_file( &path).unwrap();
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().RoadResult(), Some( &reference));
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().doc.Revision(), revision);
    jeeves_assert!( ctx, !app.Sketch( tab).unwrap().CanUndo());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, BoreApprovalInWorkbench, |ctx| {
    use crate::fascia::app::{ AppMessage, AppState };
    use crate::fascia::geometry_view::{ GeometryAction, ViewGeometry };
    use crate::fascia::sketch_view::SketchViewAction;
    use crate::fleck::{ DimensionKind, SketchDimension, SketchPoint as P, WallStatus };
    use crate::silo::Arr;

    let mut app = AppState::default();
    let _ = app.update( AppMessage::NewSketch);
    let     tab = app.tab_manager.active_tab().unwrap().id;
    let     viewer = app.SketchMut( tab).unwrap();
    let     outline = [P::ORIGIN, P::New( 60.0, 0.0), P::New( 60.0, 40.0), P::New( 0.0, 40.0)];
    viewer.doc.AddPolyline( Arr::from( &outline), true).unwrap();
    let     center = P::New( 8.0, 20.0);
    let     bore = viewer.doc.AddCircle( center, 6.0).unwrap();
    let     diameter = viewer.doc.AddDimension( SketchDimension::New(
        0, DimensionKind::Diametral, center, P::New( 14.0, 20.0), 2.0, bore));
    let     base = viewer.doc.Revision();
    viewer.history.MarkSaved( base);

    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::Extrude3d( 8.0)));
    let     job = app.output.ActiveJob().unwrap().id;
    DrainHeistJob( &mut app, job);
    let     original = app.tab_manager.active_tab().unwrap().id;
    let     before = app.Geometry( original).unwrap().Walls().unwrap().checks[0];
    let     request = |app: &mut AppState| {
        let _ = app.update( AppMessage::Geometry( original, GeometryAction::PreviewBore( before.bore)));
        let     job = app.output.ActiveJob().unwrap().id;
        DrainHeistJob( app, job);
        app.tab_manager.active_tab().unwrap().id
    };
    let     first = request( &mut app);
    let     id = request( &mut app);
    let     review = app.Geometry( id).unwrap();
    let     candidate = review.Review().unwrap().proposal.After().clone();
    jeeves_assert_eq!( ctx, candidate.checks[0].measured, 3.0);
    jeeves_assert_eq!( ctx, candidate.checks[0].radius, 5.0);
    jeeves_assert_eq!( ctx, candidate.checks[0].status, WallStatus::MeetsMinimum);
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().doc.Revision(), base);
    jeeves_assert!( ctx, !app.Sketch( tab).unwrap().CanUndo());
    let     palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    drop( ViewGeometry( id.0, review, palette, |_| ()));

    // A layer edit through the mutable layer API can leave the revision unchanged.
    app.SketchMut( tab).unwrap().doc.FindLayerMut( 0).unwrap().SetLocked( true);
    let _ = app.update( AppMessage::Geometry( id, GeometryAction::ApplyBore));
    jeeves_assert!( ctx, !app.Sketch( tab).unwrap().CanUndo());
    app.SketchMut( tab).unwrap().doc.FindLayerMut( 0).unwrap().SetLocked( false);
    let _ = app.update( AppMessage::Geometry( id, GeometryAction::ApplyBore));
    let     sketch = app.Sketch( tab).unwrap();
    jeeves_assert_eq!( ctx, sketch.doc.Revision(), candidate.revision);
    jeeves_assert_eq!( ctx, sketch.doc.FindDimension( diameter).unwrap().Value(), 10.0);
    jeeves_assert!( ctx, sketch.IsDirty());
    jeeves_assert!( ctx, app.Geometry( id).unwrap().Review().is_none());
    jeeves_assert_eq!( ctx, app.Geometry( original).unwrap().Walls().unwrap().checks[0], before);
    let _ = app.update( AppMessage::Geometry( first, GeometryAction::ApplyBore));
    let _ = app.update( AppMessage::Geometry( id, GeometryAction::ApplyBore));
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().history.UndoCount(), 1);

    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::Undo));
    let     sketch = app.Sketch( tab).unwrap();
    jeeves_assert!( ctx, !sketch.IsDirty());
    jeeves_assert_eq!( ctx, sketch.doc.FindDimension( diameter).unwrap().Value(), 12.0);
    let     restored = sketch.Generate3dExtrude( 8.0).unwrap();
    let     report = restored.Extrusion().unwrap().CheckWalls( tab.0, 3.0).unwrap();
    jeeves_assert_eq!( ctx, report.checks[0], before);
    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::Redo));
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().doc.FindDimension( diameter).unwrap().Value(), 10.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, ExtrusionWallViewerAndHost, |ctx| {
    use crate::fascia::app::{ AppMessage, AppState };
    use crate::fascia::geometry_view::{ GeometryAction, ViewGeometry };
    use crate::fascia::sketch_view::SketchViewAction;
    use crate::fenst::host::{ HeadlessHost, HostRequest, HostResponse, WallRule };
    use crate::fleck::{ ExtrusionFace, SketchPoint as P, WallStatus };
    use crate::silo::Arr;
    use crate::xeom::Point3;

    let mut app = AppState::default();
    let _ = app.update( AppMessage::NewSketch);
    let     tab = app.tab_manager.active_tab().unwrap().id;
    let     doc = &mut app.SketchMut( tab).unwrap().doc;
    let     outline = [P::ORIGIN, P::New( 60.0, 0.0), P::New( 60.0, 40.0), P::New( 0.0, 40.0)];
    let     plate = doc.AddPolyline( Arr::from( &outline), true).unwrap();
    let     bore = doc.AddCircle( P::New( 8.0, 20.0), 6.0).unwrap();
    let     rule = WallRule { model_id: tab.0, revision: doc.Revision(), units: "mm".into(), minimum: 3.0 };
    let mut host = HeadlessHost::New();
    host.OpenExtrusion( tab.0, doc.clone(), 8.0).unwrap();
    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::Extrude3d( 8.0)));
    let     job = app.output.ActiveJob().unwrap().id;
    DrainHeistJob( &mut app, job);
    let     preview = app.tab_manager.active_tab().unwrap().id;
    let     report = app.Geometry( preview).unwrap().Walls().unwrap().clone();
    let     check = report.checks[0];
    jeeves_assert_eq!( ctx, host.Handle( HostRequest::InspectWalls( rule.clone())), HostResponse::Walls( report.clone()));
    jeeves_assert_eq!( ctx, check.status.Code(), "wall.too_thin");
    jeeves_assert_eq!( ctx, check.wall, ExtrusionFace::Wall { source: plate, edge: 3 });
    jeeves_assert_eq!( ctx, check.bore, ExtrusionFace::Wall { source: bore, edge: 0 });
    jeeves_assert_eq!( ctx, check.wall_point, Point3::New( 0.0, 20.0, 4.0));
    jeeves_assert_eq!( ctx, check.bore_point, Point3::New( 2.0, 20.0, 4.0));
    jeeves_assert_eq!( ctx, check.measured, 2.0);
    jeeves_assert_eq!( ctx, check.shortfall, 1.0);
    jeeves_assert_eq!( ctx, check.radius_limit, Some( 5.0));

    let _ = app.update( AppMessage::Geometry( preview, GeometryAction::Resize( 800.0, 600.0)));
    let _ = app.update( AppMessage::Geometry( preview, GeometryAction::FocusWall( check.bore)));
    let     view = app.Geometry( preview).unwrap();
    jeeves_assert_eq!( ctx, view.SelectedWall(), Some( check));
    let     display = view.Asset().unwrap();
    let     matrix = glam::Mat4::from_cols_array( &view.CameraMatrix());
    let     project = |p| matrix.project_point3( display.DisplayPosition( p).unwrap().into());
    let     a = project( check.wall_point);
    let     b = project( check.bore_point);
    jeeves_assert!( ctx, ( a.x + b.x).abs() < 1e-5 && a.x < 0.0 && b.x > 0.0 && b.x < 1.0);
    let     palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    {
        use iced::advanced::renderer::{ Headless, Renderer };
        use iced::advanced::{ layout, widget::Tree };

        let     size = iced::Size::new( 1100.0, 760.0);
        let mut renderer = iced::futures::executor::block_on(
            iced::Renderer::new( iced::Font::DEFAULT, iced::Pixels( 14.0), Some( "tiny-skia"))).unwrap();
        let mut geometry = ViewGeometry( preview.0, view, palette, |_| ());
        let mut tree = Tree::new( geometry.as_widget());
        let     node = geometry.as_widget_mut().layout( &mut tree, &renderer,
                                                        &layout::Limits::new( iced::Size::ZERO, size));
        let     bounds = iced::Rectangle::with_size( size);
        renderer.reset( bounds);
        geometry.as_widget().draw( &tree, &mut renderer, &iced::Theme::Dark,
            &iced::advanced::renderer::Style { text_color: palette.text_primary },
            iced::advanced::Layout::new( &node), iced::mouse::Cursor::Unavailable, &bounds);
        jeeves_assert_eq!( ctx, node.bounds().size(), size);
    }
    let _ = app.update( AppMessage::Geometry( preview, GeometryAction::WallMinimum( "2".into())));
    let     view = app.Geometry( preview).unwrap();
    jeeves_assert_eq!( ctx, view.SelectedWall().unwrap().status, WallStatus::MeetsMinimum);
    jeeves_assert_eq!( ctx, view.Asset().unwrap().Extrusion().unwrap().Revision(), rule.revision);
    let _ = app.update( AppMessage::Geometry( preview, GeometryAction::WallMinimum( "NaN".into())));
    jeeves_assert!( ctx, app.Geometry( preview).unwrap().Walls().is_none());
    jeeves_assert_eq!( ctx, app.Sketch( tab).unwrap().doc.Revision(), rule.revision);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, ExtrusionFacePicking, |ctx| {
    use crate::fascia::geometry_view::{ GeometryAction, GeometryViewerState, ViewGeometry };
    use crate::fleck::{ ExtrusionFace, SketchExtrude };
    use crate::fenst::sketch::{ SketchDocument, SketchPoint };
    use std::sync::Arc;

    let mut doc = SketchDocument::New();
    let     outer = doc.AddCircle( SketchPoint::New( 0.0, 0.0), 10.0).unwrap();
    let     build = |doc: &SketchDocument, deviation| {
        Arc::new( SketchExtrude::ExtrudeWithTolerance( doc, 4.0, deviation).unwrap())
    };
    let mut view = GeometryViewerState::default();
    view.Update( GeometryAction::Resize( 800.0, 600.0));
    view.Update( GeometryAction::Axis( 0));
    view.Complete( Ok( build( &doc, 0.25)));
    view.Update( GeometryAction::PickFace( 400.0, 300.0));
    jeeves_assert_eq!( ctx, view.SelectedFace(), Some( ExtrusionFace::End( outer)));
    doc.AddCircle( SketchPoint::New( 0.0, 0.0), 4.0).unwrap();
    view.Complete( Ok( build( &doc, 0.01)));
    jeeves_assert_eq!( ctx, view.SelectedFace(), Some( ExtrusionFace::End( outer)));
    view.Update( GeometryAction::PickFace( 400.0, 300.0));
    jeeves_assert_eq!( ctx, view.SelectedFace(), None);
    view.Update( GeometryAction::Projection);
    view.Update( GeometryAction::Axis( 1));
    view.Update( GeometryAction::PickFace( 400.0, 300.0));
    jeeves_assert_eq!( ctx, view.SelectedFace(), Some( ExtrusionFace::Wall { source: outer, edge: 0 }));
    let     palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    drop( ViewGeometry( 1, &view, palette, |_| ()));
});

jeeves_test!( Fascia, BoundaryFacePickingAndRebuild, |ctx| {
    use crate::fascia::geometry_view::{ GeometryAction, GeometryViewerState };
    use crate::fleck::geometry::{ FaceHistoryEntry, FaceHistoryStatus };
    use crate::fleck::GeometryAsset;
    use crate::silo::Buff;
    use crate::Buff;
    use std::sync::Arc;

    // Unit cube with two triangles per face, mapped to boundary face IDs 10..15.
    let     points = Buff![
        [-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0],
        [-1.0, -1.0,  1.0], [1.0, -1.0,  1.0], [1.0, 1.0,  1.0], [-1.0, 1.0,  1.0],
    ];
    let     faces = Buff![
        [0, 2, 1], [0, 3, 2],
        [4, 5, 6], [4, 6, 7],
        [0, 1, 5], [0, 5, 4],
        [2, 3, 7], [2, 7, 6],
        [0, 4, 7], [0, 7, 3],
        [1, 2, 6], [1, 6, 5],
    ];
    let     make = |history| {
        let     base = GeometryAsset::FromKernelBoundary(
            "mm", 8.0, ( [-1.0; 3], [1.0; 3]), points.clone(), faces.clone(), false).unwrap();
        let     triIds = Buff![10, 10, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15];
        Arc::new( base.WithFaceHistory( history).unwrap().WithTriangleFaces( triIds).unwrap())
    };
    let     initial = Buff![
        FaceHistoryEntry { face_id: 10, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 11, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 12, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 13, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 14, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 15, status: FaceHistoryStatus::Generated, parents: Buff::New() },
    ];
    let mut view = GeometryViewerState::default();
    view.Update( GeometryAction::Resize( 800.0, 600.0));
    view.Update( GeometryAction::Axis( 0));
    view.Complete( Ok( make( initial)));
    view.Update( GeometryAction::PickFace( 400.0, 300.0));
    let     picked = view.SelectedBoundaryFace().expect( "Expected a boundary face pick");
    jeeves_assert_eq!( ctx, view.SelectedFace(), None);
    jeeves_assert_eq!( ctx, view.SelectedBoundaryHistory().unwrap().face_id, picked);

    // Rebuild where the picked face evolves (Modified) from `picked` to face ID 12.
    let     modified = Buff![
        FaceHistoryEntry { face_id: 10, status: FaceHistoryStatus::Preserved, parents: Buff![10] },
        FaceHistoryEntry { face_id: 11, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 12, status: FaceHistoryStatus::Modified, parents: Buff![picked] },
        FaceHistoryEntry { face_id: 13, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 14, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 15, status: FaceHistoryStatus::Generated, parents: Buff::New() },
    ];
    let     remapped = view.RebindBoundarySelection( make( modified));
    jeeves_assert_eq!( ctx, remapped, Some( 12));
    jeeves_assert_eq!( ctx, view.SelectedBoundaryFace(), Some( 12));

    // Rebuild where face 12 is deleted: selection must clear cleanly.
    let     deleted = Buff![
        FaceHistoryEntry { face_id: 10, status: FaceHistoryStatus::Preserved, parents: Buff![10] },
        FaceHistoryEntry { face_id: 11, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 12, status: FaceHistoryStatus::Deleted, parents: Buff![12] },
        FaceHistoryEntry { face_id: 13, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 14, status: FaceHistoryStatus::Generated, parents: Buff::New() },
        FaceHistoryEntry { face_id: 15, status: FaceHistoryStatus::Generated, parents: Buff::New() },
    ];
    let     cleared = view.RebindBoundarySelection( make( deleted));
    jeeves_assert_eq!( ctx, cleared, None);
    jeeves_assert_eq!( ctx, view.SelectedBoundaryFace(), None);
});

jeeves_test!(Fascia, Sketch3dViewportAndExtrusionIntegration, |ctx| {
    use crate::fascia::app::{AppState, AppMessage};
    use crate::fascia::sketch_inspector::SketchInspectorAction;
    use crate::fascia::sketch_view::{view_sketch_tab, SketchViewAction, SketchViewerState};
    use crate::fascia::tabs::TabKind;
    use crate::fenst::sketch::{SketchPlane, SketchPoint};

    let palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    let mut viewer = SketchViewerState::New(None, "Integration3D".to_string(), palette);

    // 1. Workplane Switching
    viewer.ProcessAction(SketchViewAction::SetWorkplane(SketchPlane::Xz()));
    jeeves_assert_eq!(ctx, viewer.doc.Plane().PresetName(), "XZ (Top)");

    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::SetPlane(SketchPlane::Yz())));
    jeeves_assert_eq!(ctx, viewer.doc.Plane().PresetName(), "YZ (Right)");

    // 2. Add closed rectangular sketch profile
    viewer.ProcessAction(SketchViewAction::SetWorkplane(SketchPlane::Xy()));
    viewer.doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 0.0)).unwrap();
    viewer.doc.AddLine(SketchPoint::New(50.0, 0.0), SketchPoint::New(50.0, 30.0)).unwrap();
    viewer.doc.AddLine(SketchPoint::New(50.0, 30.0), SketchPoint::New(0.0, 30.0)).unwrap();
    viewer.doc.AddLine(SketchPoint::New(0.0, 30.0), SketchPoint::New(0.0, 0.0)).unwrap();

    // 3. 3D Wireframe Generation
    let wire_res = viewer.Generate3dWireframe();
    jeeves_assert!(ctx, wire_res.is_ok());
    let wire_asset = wire_res.unwrap();
    jeeves_assert!(ctx, wire_asset.VertexCount() > 0);
    jeeves_assert!(ctx, wire_asset.Edges().Size() > 0);

    // 4. 3D Solid Extrude Generation
    let ext_res = viewer.Generate3dExtrude(25.0);
    jeeves_assert!(ctx, ext_res.is_ok());
    let ext_asset = ext_res.unwrap();
    jeeves_assert!(ctx, ext_asset.VertexCount() > 0);
    jeeves_assert!(ctx, ext_asset.Triangles().Size() > 0);
    jeeves_assert!(ctx, ext_asset.FaceCount() > 0);

    viewer.doc.SetUnits( "cm");
    let     revision = viewer.doc.Revision();

    // 5. App-level message dispatch and 3D tab integration
    let mut app = AppState::default();
    let (_, _, sketch_tab_id) = app.tab_manager.open_sketch(None, viewer.title.clone());
    app.SetDocument(sketch_tab_id, crate::fascia::TabDocument::Sketch(Box::new(viewer))).unwrap();

    // Trigger 3D Extrude via App message and complete background job
    let _ = app.update(AppMessage::Sketch(sketch_tab_id, SketchViewAction::Extrude3d(25.0)));
    let     extrudeId = app.output.ActiveJob().unwrap().id;
    DrainHeistJob( &mut app, extrudeId);
    jeeves_assert!( ctx, matches!( &app.output.GetJob( extrudeId).unwrap().status,
        crate::fascia::output::JobStatus::Completed { summary, .. } if summary.contains( "25 cm")));
    let active_tab = app.tab_manager.active_tab().expect("active 3D tab");
    jeeves_assert_eq!(ctx, active_tab.kind, TabKind::ObjViewer);
    jeeves_assert!(ctx, active_tab.title.contains("Extrude: Integration3D"));
    let     geometry = app.Geometry( active_tab.id).unwrap();
    let     preview = geometry.Preview().unwrap();
    jeeves_assert_eq!( ctx, preview.revision, revision);
    jeeves_assert_eq!( ctx, preview.detail, "25 cm");
    jeeves_assert_eq!( ctx, geometry.Asset().unwrap().FaceCount(), ext_asset.FaceCount());
    drop( crate::fascia::geometry_view::ViewGeometry( active_tab.id.0, geometry, palette, |_| ()));

    // Trigger 3D Wireframe via App message and complete background job
    let _ = app.update(AppMessage::Sketch(sketch_tab_id, SketchViewAction::View3dWireframe));
    let     wireId = app.output.ActiveJob().unwrap().id;
    DrainHeistJob( &mut app, wireId);
    let active_wire_tab = app.tab_manager.active_tab().expect("active wireframe tab");
    jeeves_assert_eq!(ctx, active_wire_tab.kind, TabKind::ObjViewer);
    jeeves_assert!(ctx, active_wire_tab.title.contains("3D: Integration3D"));
    let     wire = app.Geometry( active_wire_tab.id).unwrap();
    jeeves_assert_eq!( ctx, wire.Mode(), crate::swarm::viewport::RenderMode::Wireframe);
    jeeves_assert_eq!( ctx, wire.Asset().unwrap().Edges().Size(), wire_asset.Edges().Size());
    drop( crate::fascia::geometry_view::ViewGeometry( active_wire_tab.id.0, wire, palette, |_| ()));

    // 6. View rendering check
    let v_ref = app.Sketch(sketch_tab_id).unwrap();
    let ui_elem = view_sketch_tab(sketch_tab_id, v_ref, palette, |_| ());
    drop(ui_elem);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchContextMenuAndWorkplaneOffsetIntegration, |ctx| {
    use crate::fascia::sketch_canvas::SketchCanvasAction;
    use crate::fascia::sketch_inspector::SketchInspectorAction;
    use crate::fascia::sketch_view::{view_sketch_tab, SketchViewAction, SketchViewerState};
    use crate::fascia::tabs::TabId;
    use crate::fascia::theme::FasciaTheme;
    use crate::fenst::sketch::{SketchPlane, SketchPoint};

    let palette = FasciaTheme::WindowsDark.palette();
    let mut viewer = SketchViewerState::New(None, "ContextHarmonize".to_string(), palette);

    // 1. Initial context menu is None
    jeeves_assert!(ctx, viewer.context_menu.is_none());

    // 2. OpenContextMenu sets coordinates
    viewer.ProcessAction(SketchViewAction::OpenContextMenu([120.0, 240.0]));
    jeeves_assert_eq!(ctx, viewer.context_menu, Some([120.0, 240.0]));

    // 3. Render with active context menu renders cleanly without panicking
    let elem_with_menu = view_sketch_tab(TabId(99), &viewer, palette, |_| ());
    drop(elem_with_menu);

    // 4. DismissContextMenu clears coordinates
    viewer.ProcessAction(SketchViewAction::DismissContextMenu);
    jeeves_assert!(ctx, viewer.context_menu.is_none());

    // 5. CanvasAction::ContextMenu sets coordinates
    viewer.ProcessAction(SketchViewAction::CanvasAction(SketchCanvasAction::ContextMenu([300.0, 150.0])));
    jeeves_assert_eq!(ctx, viewer.context_menu, Some([300.0, 150.0]));
    viewer.ProcessAction(SketchViewAction::DismissContextMenu);
    jeeves_assert!(ctx, viewer.context_menu.is_none());

    // 6. OffsetWorkplane shifts normal
    let initial_origin = viewer.doc.Plane().Origin();
    jeeves_assert_eq!(ctx, initial_origin[2], 0.0);

    viewer.ProcessAction(SketchViewAction::OffsetWorkplane(10.0));
    jeeves_assert_eq!(ctx, viewer.doc.Plane().Origin()[2], 10.0);
    jeeves_assert!(ctx, viewer.status_message.as_ref().unwrap().contains("offset by +10.0 mm"));

    viewer.ProcessAction(SketchViewAction::OffsetWorkplane(-25.0));
    jeeves_assert_eq!(ctx, viewer.doc.Plane().Origin()[2], -15.0);

    // 7. Context menu operations on entity: duplicate, construction toggle, delete
    let line_id = viewer.doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(40.0, 40.0)).unwrap();
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::SelectEntity(line_id)));
    jeeves_assert_eq!(ctx, viewer.tool_ctrl.SelectedEntityId(), line_id);

    // Toggle construction via inspector
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::ToggleEntityConstruction(line_id)));
    jeeves_assert!(ctx, viewer.doc.FindEntity(line_id).unwrap().IsConstruction());

    // Duplicate entity
    viewer.ProcessAction(SketchViewAction::InspectorAction(SketchInspectorAction::DuplicateEntity(line_id)));
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 2);

    // Delete selected entity
    viewer.ProcessAction(SketchViewAction::DeleteSelected);
    jeeves_assert_eq!(ctx, viewer.doc.EntityCount(), 1);

    // Workplane preset switching
    viewer.ProcessAction(SketchViewAction::SetWorkplane(SketchPlane::Yz()));
    jeeves_assert_eq!(ctx, viewer.doc.Plane().PresetName(), "YZ (Right)");

    // Final render verification
    let final_ui = view_sketch_tab(TabId(100), &viewer, palette, |_| ());
    drop(final_ui);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchToolControllerNumericLockDrivesCommit, |ctx| {
    use crate::fascia::sketch_tool::{
        KeyModifiers, NumericFieldKind, PointerButton, SketchInputEvent, SketchToolController,
        SketchToolKind,
    };
    use crate::fenst::sketch::{SketchDocument, SketchPoint, SketchPrimitive};

    let doc = SketchDocument::New();
    let mut ctrl = SketchToolController::New();
    ctrl.SetTool(SketchToolKind::Line);

    // 1. Click start at (10, 10)
    let mods = KeyModifiers::default();
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown {
        pos:       SketchPoint::New(10.0, 10.0),
        button:    PointerButton::Left,
        modifiers: mods,
    });

    // 2. Type length 150.0 via Numeric event
    ctrl.ProcessEvent(&doc, SketchInputEvent::Numeric {
        field: NumericFieldKind::Primary,
        value: 150.0,
    });
    jeeves_assert_eq!(ctx, ctrl.LengthLock(), Some(150.0));

    // 3. Move pointer to (200, 10) -> direction +X
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerMove {
        pos:       SketchPoint::New(200.0, 10.0),
        modifiers: mods,
    });

    // 4. Click to commit line
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown {
        pos:       SketchPoint::New(200.0, 10.0),
        button:    PointerButton::Left,
        modifiers: mods,
    });

    let patch = ctrl.TakeCommittedPatch();
    jeeves_assert!(ctx, patch.is_some());
    let patch = patch.unwrap();
    jeeves_assert_eq!(ctx, patch.Added().Len(), 1);
    let entity = patch.Added().Get(0).unwrap();
    if let SketchPrimitive::Line(l) = entity.Primitive() {
        jeeves_assert_eq!(ctx, l._Start._X, 10.0);
        jeeves_assert_eq!(ctx, l._Start._Y, 10.0);
        jeeves_assert_eq!(ctx, l._End._X, 160.0);
        jeeves_assert_eq!(ctx, l._End._Y, 10.0);
        jeeves_assert!(ctx, (l.Length() - 150.0).abs() < 1e-6);
    } else {
        panic!("Expected Line primitive");
    }

    // Test Circle with radius lock
    ctrl.SetTool(SketchToolKind::Circle);
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown {
        pos:       SketchPoint::New(0.0, 0.0),
        button:    PointerButton::Left,
        modifiers: mods,
    });
    ctrl.ProcessEvent(&doc, SketchInputEvent::Numeric {
        field: NumericFieldKind::Primary,
        value: 42.5,
    });
    jeeves_assert_eq!(ctx, ctrl.RadiusLock(), Some(42.5));
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerMove {
        pos:       SketchPoint::New(100.0, 100.0),
        modifiers: mods,
    });
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown {
        pos:       SketchPoint::New(100.0, 100.0),
        button:    PointerButton::Left,
        modifiers: mods,
    });
    let patch = ctrl.TakeCommittedPatch().unwrap();
    if let SketchPrimitive::Circle(c) = patch.Added().Get(0).unwrap().Primitive() {
        jeeves_assert_eq!(ctx, c._Center._X, 0.0);
        jeeves_assert_eq!(ctx, c._Center._Y, 0.0);
        jeeves_assert_eq!(ctx, c._Radius, 42.5);
    } else {
        panic!("Expected Circle primitive");
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchDimensionSelectionAndDeletion, |ctx| {
    use crate::fascia::sketch_tool::{
        KeyModifiers, PointerButton, SketchInputEvent, SketchToolController, SketchToolKind,
    };
    use crate::fenst::sketch::{SketchDocument, SketchPoint};
    use crate::fenst::sketch_dimension::{DimensionKind, SketchDimension};

    let mut doc = SketchDocument::New();
    let l_id = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0)).unwrap();
    let dim = SketchDimension::New(
        1,
        DimensionKind::LinearAligned,
        SketchPoint::New(0.0, 0.0),
        SketchPoint::New(100.0, 0.0),
        20.0,
        l_id,
    );
    doc.AddDimension(dim);
    jeeves_assert_eq!(ctx, doc.Dimensions().Len(), 1);

    let mut ctrl = SketchToolController::New();
    ctrl.SetTool(SketchToolKind::Select);

    // Dimension line for p1=(0,0), p2=(100,0), offset=20 is along y=20 from x=0 to x=100.
    // Click at (50.0, 20.0)
    let mods = KeyModifiers::default();
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown {
        pos:       SketchPoint::New(50.0, 20.0),
        button:    PointerButton::Left,
        modifiers: mods,
    });

    jeeves_assert_eq!(ctx, ctrl.SelectedDimensionId(), 1);
    jeeves_assert_eq!(ctx, ctrl.SelectedEntityId(), u32::MAX);

    // Press Delete key
    ctrl.ProcessEvent(&doc, SketchInputEvent::KeyDown {
        key_escape: false,
        key_enter:  false,
        key_delete: true,
        modifiers:  mods,
    });

    let patch = ctrl.TakeCommittedPatch();
    jeeves_assert!(ctx, patch.is_some());
    let patch = patch.unwrap();
    jeeves_assert_eq!(ctx, patch.RemovedDimensions().Len(), 1);
    jeeves_assert_eq!(ctx, patch.RemovedDimensions().Get(0).unwrap()._Id, 1);
    jeeves_assert_eq!(ctx, ctrl.SelectedDimensionId(), u32::MAX);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchMultiPickToolPreservesStateOnError, |ctx| {
    use crate::fascia::sketch_tool::{
        KeyModifiers, PointerButton, SketchInputEvent, SketchToolController, SketchToolKind,
    };
    use crate::fenst::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    let l1 = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 0.0)).unwrap();
    let _l2 = doc.AddLine(SketchPoint::New(0.0, 20.0), SketchPoint::New(50.0, 20.0)).unwrap();

    let mut ctrl = SketchToolController::New();
    ctrl.SetTool(SketchToolKind::Fillet);
    ctrl.SetFilletRadius(5.0);

    let mods = KeyModifiers::default();
    // Pick line 1
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown {
        pos:       SketchPoint::New(25.0, 0.0),
        button:    PointerButton::Left,
        modifiers: mods,
    });
    jeeves_assert_eq!(ctx, ctrl.SelectedEntityId(), l1);

    // Pick line 2 (parallel lines - fillet will fail)
    ctrl.ProcessEvent(&doc, SketchInputEvent::PointerDown {
        pos:       SketchPoint::New(25.0, 20.0),
        button:    PointerButton::Left,
        modifiers: mods,
    });

    // Error is set and first picked line is preserved
    jeeves_assert!(ctx, ctrl.LastError().is_some());
    jeeves_assert!(ctx, ctrl.TakeCommittedPatch().is_none());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchBroadPhaseCandidateFiltering, |ctx| {
    use crate::fascia::sketch_tool::{
        SketchToolController, SketchToolKind,
    };
    use crate::fenst::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    // Add 1,000 horizontal lines distributed along X
    for i in 0..1000 {
        let x = (i as f64) * 50.0;
        doc.AddLine(SketchPoint::New(x, 0.0), SketchPoint::New(x + 20.0, 0.0))
            .expect("add line");
    }
    jeeves_assert_eq!(ctx, doc.EntityCount(), 1000);

    let mut ctrl = SketchToolController::New();
    ctrl.SetTool(SketchToolKind::Select);

    // Hit test near entity at index 400 (x = 20000.0)
    let hit_id = ctrl.HitTestEntity(&doc, SketchPoint::New(20010.0, 0.0), 5.0);
    jeeves_assert!(ctx, hit_id != u32::MAX);
    let entity = doc.FindEntity(hit_id).expect("found hit entity");
    jeeves_assert_eq!(ctx, entity.CachedBounds()._Min._X, 20000.0);

    // Hit test far in empty space
    let miss_id = ctrl.HitTestEntity(&doc, SketchPoint::New(20010.0, 100.0), 5.0);
    jeeves_assert_eq!(ctx, miss_id, u32::MAX);

    // Snap test near entity at index 800 (x = 40000.0)
    let snap_pt = ctrl.EvaluateSnap(&doc, SketchPoint::New(40002.0, 1.0));
    jeeves_assert_eq!(ctx, snap_pt._X, 40000.0);
    jeeves_assert_eq!(ctx, snap_pt._Y, 0.0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchModelSpaceTessellationCaching, |ctx| {
    use crate::fascia::sketch_canvas::SketchCanvasState;
    use crate::fenst::sketch::SketchPoint;
    use crate::silo::Stash;

    let mut state = SketchCanvasState::New();
    // Populate curve cache for entity 1 and 2
    let mut s1 = Stash::New();
    s1.Push(SketchPoint::New(0.0, 0.0));
    s1.Push(SketchPoint::New(1.0, 1.0));
    let mut s2 = Stash::New();
    s2.Push(SketchPoint::New(2.0, 2.0));
    s2.Push(SketchPoint::New(3.0, 3.0));
    state.InsertCachedCurve(1, 0, s1.IntoBuff());
    state.InsertCachedCurve(2, 0, s2.IntoBuff());
    jeeves_assert_eq!(ctx, state.CurveCacheCount(), 2);

    // InvalidateAll (pan/zoom redraw) does NOT clear curve cache
    state.InvalidateAll();
    jeeves_assert_eq!(ctx, state.CurveCacheCount(), 2);

    // InvalidateGeometry (geometry changed) clears curve cache
    state.InvalidateGeometry();
    jeeves_assert_eq!(ctx, state.CurveCacheCount(), 0);
});

//-------------------------------------------------------------------------------------------------

// Hold the actual worker reply so tests can deliver it after a later edit or close.
fn  TakePreview( app: &mut AppState, tab: TabId) -> ( crate::fascia::output::JobId, crate::fascia::HeistUiEvent)
{
    use crate::fascia::{ HeistUiEvent, SketchViewAction };

    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::View3dWireframe));
    let     jobs = app.output.Jobs();
    let     id = jobs[jobs.Size() - 1].id;
    let     deadline = std::time::Instant::now() + std::time::Duration::from_secs( 5);
    let mut reply = None;
    loop {
        assert!( std::time::Instant::now() < deadline, "Timed out waiting for preview");
        match app.heist.PollTestEvent() {
            Some( event @ HeistUiEvent::SketchCompleted { job_id, .. }) if job_id == id => reply = Some( event),
            Some( HeistUiEvent::Finished { job_id }) if job_id == id => return ( id, reply.expect( "Missing preview")),
            Some( event) => { let _ = app.update( AppMessage::HeistEvent( event)); }
            None => std::thread::yield_now(),
        }
    }
}

//-------------------------------------------------------------------------------------------------
jeeves_test!( Fascia, SketchPreviewPublicationOrderAndClosure, |ctx| {
    use crate::fascia::{ HeistUiEvent, output::JobStatus };

    let mut app = AppState::new();
    let _ = app.update( AppMessage::NewSketch);
    let     tab = app.tab_manager.active_tab().unwrap().id;
    let     index = app.tab_manager.active_index().unwrap();
    let     ( first, late) = TakePreview( &mut app, tab);
    let     ( second, ready) = TakePreview( &mut app, tab);
    let mut mismatch = ready.clone();
    if let HeistUiEvent::SketchCompleted { job_id, .. } = &mut mismatch {
        *job_id = first;
    }
    let _ = app.update( AppMessage::HeistEvent( mismatch));
    jeeves_assert_eq!( ctx, app.GeometryCount(), 0);
    let _ = app.update( AppMessage::HeistEvent( ready.clone()));
    let _ = app.update( AppMessage::HeistEvent( ready));
    jeeves_assert!( ctx, app.output.Entries().Any( |entry| entry.message.contains( "job already finished")));
    let _ = app.update( AppMessage::HeistEvent( late));
    let _ = app.update( AppMessage::HeistEvent( HeistUiEvent::Finished { job_id: first }));
    jeeves_assert_eq!( ctx, app.GeometryCount(), 1);
    let     accepted = app.output.GetJob( second).unwrap();
    jeeves_assert!( ctx, matches!( accepted.status, JobStatus::Completed { .. }));
    jeeves_assert!( ctx, accepted.timing.is_some());
    jeeves_assert!( ctx, app.output.GetJob( first).unwrap().cancel_reason.as_deref()
        .is_some_and( |reason| reason.contains( "superseded")));

    let     ( missing, discarded) = TakePreview( &mut app, tab);
    let _ = app.update( AppMessage::HeistEvent( HeistUiEvent::Finished { job_id: missing }));
    let _ = app.update( AppMessage::HeistEvent( discarded));
    jeeves_assert!( ctx, matches!( app.output.GetJob( missing).unwrap().status, JobStatus::Failed { .. }));

    let     ( stopped, afterStop) = TakePreview( &mut app, tab);
    let _ = app.update( AppMessage::CancelJob( stopped));
    let _ = app.update( AppMessage::HeistEvent( afterStop));
    jeeves_assert_eq!( ctx, app.output.GetJob( stopped).unwrap().status, JobStatus::Cancelled);
    jeeves_assert_eq!( ctx, app.output.GetJob( stopped).unwrap().cancel_reason.as_deref(), Some( "Cancellation requested"));

    let     ( closed, afterClose) = TakePreview( &mut app, tab);
    let _ = app.update( AppMessage::CloseTab( index));
    let _ = app.update( AppMessage::HeistEvent( afterClose));
    jeeves_assert_eq!( ctx, app.output.GetJob( closed).unwrap().cancel_reason.as_deref(), Some( "Source sketch closed"));
    jeeves_assert_eq!( ctx, app.GeometryCount(), 1);
    jeeves_assert_eq!( ctx, app.output.ActiveJobCount(), 0);
});

//-------------------------------------------------------------------------------------------------
jeeves_test!( Fascia, SketchPreviewRejectsEditsAndReportsFailure, |ctx| {
    use crate::fascia::app::{ AppMessage, AppState };
    use crate::fascia::output::JobStatus;
    use crate::fascia::sketch_view::SketchViewAction;

    let mut app = AppState::new();
    let _ = app.update( AppMessage::NewSketch);
    let     tab = app.tab_manager.active_tab().unwrap().id;
    let     count = app.tab_manager.tabs().Len();

    // Change only the revision before draining the result, leaving the token and generation intact.
    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::View3dWireframe));
    let     stale = app.output.ActiveJob().unwrap().id;
    app.SketchMut( tab).unwrap().doc.SetUnits( "cm");
    DrainHeistJob( &mut app, stale);
    jeeves_assert_eq!( ctx, app.tab_manager.tabs().Len(), count);
    jeeves_assert!( ctx, matches!( app.output.GetJob( stale).unwrap().status, JobStatus::Cancelled));
    jeeves_assert!( ctx, app.output.GetJob( stale).unwrap().cancel_reason.as_deref()
        .is_some_and( |reason| reason.contains( "Skipped preview for revision")));

    // The generic Finished event must preserve a failed kernel result.
    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::Extrude3d( 5.0)));
    let     failed = app.output.ActiveJob().unwrap().id;
    DrainHeistJob( &mut app, failed);
    jeeves_assert_eq!( ctx, app.tab_manager.tabs().Len(), count);
    jeeves_assert!( ctx, matches!( &app.output.GetJob( failed).unwrap().status,
        JobStatus::Failed { error } if error.contains( "closed profile") && error == &app.status_info.message));
});

//-------------------------------------------------------------------------------------------------
jeeves_test!(Fascia, SketchAsyncJobBridgeAndStaleGenerationCancellation, |ctx| {
    use crate::fascia::app::{AppMessage, AppState};
    use crate::fascia::sketch_job::{ExecuteSketchJob, SketchJobKind, SketchJobOutcome};
    use crate::fenst::sketch::SketchPoint;
    use crate::fleck::RevolveAxis;
    use std::sync::atomic::Ordering;

    let mut app = AppState::new();
    let _ = app.update(AppMessage::NewSketch);
    let tab_id = app.tab_manager.active_tab().unwrap().id;

    // Draw a rectangle from (10, 0) to (30, 20)
    {
        let viewer = app.SketchMut(tab_id).unwrap();
        viewer.doc.AddLine(SketchPoint::New(10.0, 0.0), SketchPoint::New(30.0, 0.0)).unwrap();
        viewer.doc.AddLine(SketchPoint::New(30.0, 0.0), SketchPoint::New(30.0, 20.0)).unwrap();
        viewer.doc.AddLine(SketchPoint::New(30.0, 20.0), SketchPoint::New(10.0, 20.0)).unwrap();
        viewer.doc.AddLine(SketchPoint::New(10.0, 20.0), SketchPoint::New(10.0, 0.0)).unwrap();
    }

    // 1. Begin job 1 (Revolve)
    let (job_gen1, token1, snap1) = app.SketchMut(tab_id).unwrap().BeginJob();
    let     firstRevision = snap1.revision;
    let outcome1 = iced::futures::executor::block_on(ExecuteSketchJob(
        snap1,
        SketchJobKind::Revolve { axis: RevolveAxis::Y, angle_deg: 360.0 },
        token1.clone(),
    ));
    jeeves_assert!(ctx, matches!(outcome1, SketchJobOutcome::Revolve { ref asset, .. } if asset.is_ok()));

    // 2. Modify sketch by beginning job 2 before job 1 completes (superseding job 1)
    let (job_gen2, token2, snap2) = app.SketchMut(tab_id).unwrap().BeginJob();
    jeeves_assert_eq!(ctx, job_gen2, 2);
    jeeves_assert!(ctx, token1.load(Ordering::Acquire)); // Token 1 cancelled!

    // 3. Complete job 1 with stale generation and cancelled token
    let tabs_before = app.tab_manager.tabs().Len();
    let _ = app.update(AppMessage::SketchJobCompleted {
        tab_id,
        generation: job_gen1,
        cancellation: token1,
        snapshot_rev: firstRevision,
        outcome: outcome1,
    });
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabs_before); // Stale job discarded!

    // 4. Complete job 2 with valid generation and token
    let     secondRevision = snap2.revision;
    let outcome2 = iced::futures::executor::block_on(ExecuteSketchJob(
        snap2,
        SketchJobKind::Wireframe,
        token2.clone(),
    ));
    let _ = app.update(AppMessage::SketchJobCompleted {
        tab_id,
        generation: job_gen2,
        cancellation: token2,
        snapshot_rev: secondRevision,
        outcome: outcome2,
    });
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabs_before + 1); // Opened 3D wireframe tab!
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchAsyncOrderedSaveMarksCleanOnlyIfRevisionMatches, |ctx| {
    use crate::fascia::app::{AppMessage, AppState};
    use crate::fascia::sketch_job::{ExecuteSketchJob, SketchJobKind, SketchJobOutcome};
    use crate::fenst::sketch::SketchPoint;

    let mut app = AppState::new();
    let _ = app.update(AppMessage::NewSketch);
    let tab_id = app.tab_manager.active_tab().unwrap().id;
    let save_path = std::env::temp_dir().join(format!("test-async-save-{}.flx", std::process::id()));

    // 1. Add line at revision 1
    {
        let viewer = app.SketchMut(tab_id).unwrap();
        viewer.doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 0.0)).unwrap();
        jeeves_assert_eq!(ctx, viewer.doc.Revision(), 1);
    }

    // 2. Begin save for snapshot at revision 1
    let (job_gen, token, snap) = app.SketchMut(tab_id).unwrap().BeginJob();
    let snap_rev = snap.revision;
    jeeves_assert_eq!(ctx, snap_rev, 1);

    let outcome = iced::futures::executor::block_on(ExecuteSketchJob(
        snap,
        SketchJobKind::Save(save_path.clone()),
        token.clone(),
    ));
    jeeves_assert!(ctx, matches!(outcome, SketchJobOutcome::Save { ref metadata, .. } if metadata.is_ok()));

    // 3. User edits sketch WHILE save was executing (revision increases to 2)
    {
        let viewer = app.SketchMut(tab_id).unwrap();
        viewer.doc.AddLine(SketchPoint::New(50.0, 0.0), SketchPoint::New(50.0, 50.0)).unwrap();
        jeeves_assert_eq!(ctx, viewer.doc.Revision(), 2);
    }

    // 4. Complete save for snapshot revision 1: document must remain dirty!
    let _ = app.update(AppMessage::SketchJobCompleted {
        tab_id,
        generation: job_gen,
        cancellation: token,
        snapshot_rev: snap_rev,
        outcome,
    });
    let viewer = app.Sketch(tab_id).unwrap();
    jeeves_assert!(ctx, viewer.IsDirty()); // Remained dirty because rev 2 != snap_rev 1!
    jeeves_assert_eq!(ctx, viewer.path.as_ref().unwrap(), &save_path);

    // 5. Subsequent save at current revision marks document clean
    let (job_gen2, token2, snap2) = app.SketchMut(tab_id).unwrap().BeginJob();
    let snap_rev2 = snap2.revision;
    jeeves_assert_eq!(ctx, snap_rev2, 2);

    let outcome2 = iced::futures::executor::block_on(ExecuteSketchJob(
        snap2,
        SketchJobKind::Save(save_path.clone()),
        token2.clone(),
    ));
    let _ = app.update(AppMessage::SketchJobCompleted {
        tab_id,
        generation: job_gen2,
        cancellation: token2,
        snapshot_rev: snap_rev2,
        outcome: outcome2,
    });
    let viewer2 = app.Sketch(tab_id).unwrap();
    jeeves_assert!(ctx, !viewer2.IsDirty()); // Clean now!

    let _ = std::fs::remove_file(save_path);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchSaveAndCloseWaitsForPublication, |ctx| {
    use crate::fascia::app::SketchCloseDecision;
    use crate::fascia::output::JobStatus;
    use crate::fascia::sketch_view::{SketchViewAction, SketchViewerState};
    use crate::fenst::sketch::SketchPoint;

    let     root = std::env::temp_dir().join(format!("trellis-save-{}", crate::flux::FluxFile::NewId().unwrap()));
    std::fs::create_dir(&root).unwrap();
    let     path = root.join("sketch.flx");
    let     mut app = AppState::new();
    let _ = app.update(AppMessage::NewSketch);
    let     tabId = app.tab_manager.active_tab().unwrap().id;
    let     tabIndex = app.tab_manager.active_index().unwrap();
    let     viewer = app.SketchMut(tabId).unwrap();
    viewer.doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 0.0)).unwrap();
    viewer.doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(0.0, 50.0)).unwrap();
    viewer.SaveToFile(&path).unwrap();
    viewer.tool_ctrl.SetSelectedEntityId(viewer.doc.Entities()[0].Id());
    let _ = app.update(AppMessage::Sketch(tabId, SketchViewAction::DeleteSelected));
    let     revision = app.Sketch(tabId).unwrap().doc.Revision();
    let _ = app.update(AppMessage::SaveCurrentFile);
    let     saveJob = app.output.ActiveJob().unwrap().id;
    let _ = app.update(AppMessage::SaveCurrentFile);
    jeeves_assert_eq!(ctx, app.output.Jobs().Size(), 1);
    let _ = app.update(AppMessage::CancelJob(saveJob));
    jeeves_assert!(ctx, !app.output.GetJob(saveJob).unwrap().status.IsTerminal());
    let _ = app.update(AppMessage::Sketch(tabId, SketchViewAction::Undo));
    let _ = app.update(AppMessage::Sketch(tabId, SketchViewAction::View3dWireframe));
    let _ = app.update(AppMessage::NewFile);
    DrainHeistJob(&mut app, saveJob);
    jeeves_assert!(ctx, matches!(&app.output.GetJob(saveJob).unwrap().status, JobStatus::Completed { summary, .. }
        if summary.contains(&format!("revision {revision}"))));
    let     saved = SketchViewerState::FromFile(path.clone(), app.palette()).unwrap();
    jeeves_assert_eq!(ctx, saved.doc.EntityCount(), 1);
    jeeves_assert_eq!(ctx, app.Sketch(tabId).unwrap().doc.EntityCount(), 2);
    jeeves_assert!(ctx, app.Sketch(tabId).unwrap().IsDirty());
    let     tabs = app.tab_manager.tabs();
    jeeves_assert_eq!(ctx, tabs[tabIndex as u32].path.as_ref(), Some(&path));
    let _ = app.update(AppMessage::Sketch(tabId, SketchViewAction::Redo));
    jeeves_assert!(ctx, !app.Sketch(tabId).unwrap().IsDirty());
    let _ = app.update(AppMessage::Sketch(tabId, SketchViewAction::Undo));

    let _ = app.update(AppMessage::CloseTab(tabIndex));
    let _ = app.update(AppMessage::ResolveSketchClose(SketchCloseDecision::Save));
    let     closeJob = app.output.Jobs()[app.output.Jobs().Size() - 1].id;
    jeeves_assert!(ctx, app.Sketch(tabId).is_some());
    DrainHeistJob(&mut app, closeJob);
    jeeves_assert!(ctx, app.Sketch(tabId).is_none());
    let     saved = SketchViewerState::FromFile(path.clone(), app.palette()).unwrap();
    jeeves_assert_eq!(ctx, saved.doc.EntityCount(), 2);

    let     blocked = root.join("blocked.flx");
    std::fs::create_dir(&blocked).unwrap();
    let _ = app.update(AppMessage::NewSketch);
    let     failedTab = app.tab_manager.active_tab().unwrap().id;
    app.SketchMut(failedTab).unwrap().doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(25.0, 0.0)).unwrap();
    let _ = app.update(AppMessage::Sketch(failedTab, SketchViewAction::PathChanged(blocked.to_string_lossy().into_owned())));
    let _ = app.update(AppMessage::CloseActiveTab);
    let _ = app.update(AppMessage::ResolveSketchClose(SketchCloseDecision::Save));
    let     before = app.output.Jobs().Size();
    let _ = app.update(AppMessage::Sketch(failedTab, SketchViewAction::CancelOverwrite));
    jeeves_assert_eq!(ctx, app.output.Jobs().Size(), before);
    let _ = app.update(AppMessage::CloseActiveTab);
    let _ = app.update(AppMessage::ResolveSketchClose(SketchCloseDecision::Save));
    let _ = app.update(AppMessage::Sketch(failedTab, SketchViewAction::ConfirmOverwrite));
    let     failedJob = app.output.Jobs()[before].id;
    DrainHeistJob(&mut app, failedJob);
    jeeves_assert!(ctx, matches!(app.output.GetJob(failedJob).unwrap().status, JobStatus::Failed { .. }));
    jeeves_assert!(ctx, app.Sketch(failedTab).unwrap().IsDirty());
    jeeves_assert!(ctx, blocked.is_dir());
    jeeves_assert_eq!(ctx, std::fs::read_dir(&root).unwrap().count(), 2);
    std::fs::remove_dir(blocked).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, SketchAsyncJobCancelledTokenSkipsExecution, |ctx| {
    use crate::fascia::sketch_job::{ExecuteSketchJob, SketchDocumentSnapshot, SketchJobKind, SketchJobOutcome};
    use crate::fenst::sketch::SketchDocument;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let doc = SketchDocument::New();
    let snap = SketchDocumentSnapshot::New(&doc, None, None, "Test".into());
    let token = Arc::new(AtomicBool::new(true)); // Already cancelled

    let outcome = iced::futures::executor::block_on(ExecuteSketchJob(
        snap,
        SketchJobKind::Wireframe,
        token,
    ));
    jeeves_assert!(ctx, matches!(outcome, SketchJobOutcome::Cancelled));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, CaskViewerHierarchicalNavigationAndLiveProbing, |ctx| {
    use crate::fascia::cask_view::{Cask2dViewerState, LogicLevel, SchematicProbeState};

    // 1. Verify Probe State and Logic Level Colors
    let mut probe = SchematicProbeState::New();
    jeeves_assert!( ctx, !probe.IsOverlayActive());
    probe.ToggleOverlay();
    jeeves_assert!( ctx, probe.IsOverlayActive());

    probe.SetSignal( "clk", LogicLevel::One);
    probe.SetSignal( "rst_n", LogicLevel::Zero);
    probe.SetSignal( "data", LogicLevel::HighZ);
    probe.SetSignal( "bus[0]", LogicLevel::Unknown);

    jeeves_assert_eq!( ctx, probe.GetSignal( "clk" ), Some( LogicLevel::One));
    jeeves_assert_eq!( ctx, probe.GetSignal( "rst_n" ), Some( LogicLevel::Zero));
    jeeves_assert_eq!( ctx, probe.GetSignal( "data" ), Some( LogicLevel::HighZ));
    jeeves_assert_eq!( ctx, probe.GetSignal( "bus[0]" ), Some( LogicLevel::Unknown));
    jeeves_assert_eq!( ctx, probe.GetSignal( "unconnected" ), None);

    let clkCol = probe.GetSignal( "clk" ).unwrap().Color();
    jeeves_assert!( ctx, clkCol.g > clkCol.r && clkCol.g > clkCol.b, "High signal must be green");

    let rstCol = probe.GetSignal( "rst_n" ).unwrap().Color();
    jeeves_assert!( ctx, rstCol.b > rstCol.r, "Low signal must be blue");

    let undefCol = probe.GetSignal( "bus[0]" ).unwrap().Color();
    jeeves_assert!( ctx, undefCol.r > undefCol.g && undefCol.r > undefCol.b, "Undefined signal must be red");

    // 2. Verify Hierarchical Navigation and Breadcrumb Stack
    let mut viewer = Cask2dViewerState::FromUri( "xplr://settings".to_string());
    jeeves_assert!( ctx, !viewer.CanPop());
    let initialCrumbs = viewer.Breadcrumbs();
    jeeves_assert!( ctx, !initialCrumbs.is_empty());
    jeeves_assert_eq!( ctx, initialCrumbs[0].Name(), "settings");

    viewer.zoom = 1.5;
    viewer.pan = [ 100.0, 200.0 ];

    viewer.PushHierarchy( "appearance");
    jeeves_assert!( ctx, viewer.CanPop());
    jeeves_assert_eq!( ctx, viewer.uri, "xplr://settings/appearance");

    let pushedCrumbs = viewer.Breadcrumbs();
    jeeves_assert_eq!( ctx, pushedCrumbs.len(), 2);
    jeeves_assert_eq!( ctx, pushedCrumbs[0].Name(), "settings");
    jeeves_assert_eq!( ctx, pushedCrumbs[1].Name(), "appearance");

    // Pop hierarchy restores previous zoom/pan
    let popped = viewer.PopHierarchy();
    jeeves_assert!( ctx, popped);
    jeeves_assert_eq!( ctx, viewer.uri, "xplr://settings");
    jeeves_assert_eq!( ctx, viewer.zoom, 1.5);
    jeeves_assert_eq!( ctx, viewer.pan, [ 100.0, 200.0 ]);
    jeeves_assert!( ctx, !viewer.CanPop());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, WaveformViewerBusExpansionAndDualMeasurementCursors, |ctx| {
    use crate::fascia::waveform::{WaveformAction, WaveformState};
    use crate::fenst::waveform::{CursorMarker, WaveformModel, WaveformRadix, WaveformSignal};
    use crate::silo::{Arr, Buff};
    use std::sync::Arc;

    // 1. Verify WaveformRadix Formatting
    let hex = WaveformRadix::Hex;
    let dec = WaveformRadix::Decimal;
    let bin = WaveformRadix::Binary;
    let asc = WaveformRadix::Ascii;

    jeeves_assert_eq!( ctx, hex.Format( "b10111100", 8), "hBC");
    jeeves_assert_eq!( ctx, dec.Format( "b10111100", 8), "188");
    jeeves_assert_eq!( ctx, bin.Format( "b10111100", 8), "b10111100");
    jeeves_assert_eq!( ctx, asc.Format( "b01000001", 8), "'A'");

    // Indeterminate states
    jeeves_assert_eq!( ctx, hex.Format( "bx01", 3), "x");
    jeeves_assert_eq!( ctx, dec.Format( "bz11", 3), "z");

    // Radix cycling
    jeeves_assert_eq!( ctx, hex.Next(), WaveformRadix::Decimal);
    jeeves_assert_eq!( ctx, dec.Next(), WaveformRadix::Binary);
    jeeves_assert_eq!( ctx, bin.Next(), WaveformRadix::Ascii);
    jeeves_assert_eq!( ctx, asc.Next(), WaveformRadix::Hex);

    /// Waveform test signal owning timestamped changes for dual-cursor inspection.
    struct MockSignal {
        _Changes: Buff<(u64, String)>,
    }
    impl WaveformSignal for MockSignal {
        fn Scope(&self) -> &str { "top" }
        fn Name(&self) -> &str { "bus[7:0]" }
        fn FullName(&self) -> &str { "top.bus[7:0]" }
        fn Bits(&self) -> u32 { 8 }
        fn Id(&self) -> &str { "b" }
        fn Type(&self) -> &str { "reg" }
        fn Changes(&self) -> Arr<'_, (u64, String)> { self._Changes.Arr() }
        fn ChangesBetween(&self, _s: u64, _e: u64) -> Arr<'_, (u64, String)> { self._Changes.Arr() }
        fn ValueAt(&self, time: u64) -> &str {
            if time >= 50 { "b10101010" } else { "b00000000" }
        }
        fn PreviousChange(&self, _time: u64) -> Option<u64> { Some(0) }

        // Next change
        fn NextChange(&self, _time: u64) -> Option<u64> { Some(50) }
    }

    /// Controlled signal model used to exercise waveform presentation.
    struct MockModel {
        _Signal: MockSignal,
    }
    impl WaveformModel for MockModel {
        fn TimeMin(&self) -> u64 { 0 }
        fn TimeMax(&self) -> u64 { 1000 }

        // Signal count
        fn SignalCount(&self) -> u32 { 1 }

        // Resolve the requested waveform signal
        fn Signal(&self, _index: u32) -> Option<&dyn WaveformSignal> { Some(&self._Signal) }
        fn FindSignal(&self, _name: &str) -> u32 { 0 }
        fn Timescale(&self) -> &str { "1ns" }
    }

    let mut stash = crate::silo::Stash::New();
    stash.Push((0, "b00000000".to_string()));
    stash.Push((50, "b10101010".to_string()));

    let model = Arc::new(MockModel {
        _Signal: MockSignal {
            _Changes: stash.IntoBuff(),
        },
    });

    let mut state = WaveformState::New(model);
    jeeves_assert_eq!( ctx, state.CursorA(), 0);
    jeeves_assert_eq!( ctx, state.CursorB(), 1000);
    jeeves_assert_eq!( ctx, state.DeltaTime(), 1000);
    jeeves_assert_eq!( ctx, state.ActiveMarker(), CursorMarker::MarkerA);

    // Set cursor markers
    state.Update( WaveformAction::SetCursorA( 100));
    state.Update( WaveformAction::SetCursorB( 150));
    jeeves_assert_eq!( ctx, state.CursorA(), 100);
    jeeves_assert_eq!( ctx, state.CursorB(), 150);
    jeeves_assert_eq!( ctx, state.DeltaTime(), 50);

    // Frequency calculation: ΔT = 50ns -> 20 MHz (20,000,000 Hz)
    let freq = state.Frequency().unwrap();
    jeeves_assert!( ctx, (freq - 20_000_000.0).abs() < 1.0, "Frequency should be 20 MHz");

    // Toggle active marker
    state.Update( WaveformAction::ToggleActiveMarker);
    jeeves_assert_eq!( ctx, state.ActiveMarker(), CursorMarker::MarkerB);
    jeeves_assert_eq!( ctx, state.CursorTime(), 150);

    // Cycle radix through state action
    jeeves_assert_eq!( ctx, state.Radix(), WaveformRadix::Hex);
    state.Update( WaveformAction::CycleRadix);
    jeeves_assert_eq!( ctx, state.Radix(), WaveformRadix::Decimal);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FrescoViewerOwnershipFailureAndViewport, |ctx| {
    use crate::fascia::app::AppState;
    use crate::fascia::math_view::FrescoAction;
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::fresco::ExprRepos;
    use crate::silo::{Stash, USeg};

    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".into(), true);
    let mut deep = x;
    USeg::FromLen(70).Traverse(|_| { deep = repos.AddCreate(deep, x); });
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("small", x));
    roots.Push(FrescoRoot::Scalar("too deep for layout", deep));
    let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    let docId = doc.Id();
    let mut app = AppState::new();
    app.close_all_tabs_internal();
    let id = app.OpenFrescoDocument(doc);
    let viewer = app.FrescoMut(id).unwrap();
    jeeves_assert_eq!(ctx, viewer.Document().Id(), docId);
    viewer.Update(FrescoAction::Resize(320.0, 180.0));
    jeeves_assert_eq!(ctx, viewer.ViewportSize(), [320.0, 180.0]);
    viewer.Update(FrescoAction::FitView);
    let bounds = viewer.Layout().unwrap().Bounds();
    let pan = viewer.Pan();
    let zoom = viewer.Zoom();
    jeeves_assert!(ctx, pan[0] + bounds.x * zoom >= 0.0);
    jeeves_assert!(ctx, pan[1] + bounds.y * zoom >= 0.0);
    jeeves_assert!(ctx, pan[0] + (bounds.x + bounds.width) * zoom <= 320.0);
    jeeves_assert!(ctx, pan[1] + (bounds.y + bounds.height) * zoom <= 180.0);
    let pointer = [150.0, 80.0];
    let before = [(pointer[0] - pan[0]) / zoom, (pointer[1] - pan[1]) / zoom];
    viewer.Update(FrescoAction::Zoom(0.8, Some(pointer)));
    jeeves_assert!(ctx, ((pointer[0] - viewer.Pan()[0]) / viewer.Zoom() - before[0]).abs() < 1e-4);
    jeeves_assert!(ctx, ((pointer[1] - viewer.Pan()[1]) / viewer.Zoom() - before[1]).abs() < 1e-4);
    viewer.Update(FrescoAction::SelectOccurrence(0));
    jeeves_assert_eq!(ctx, viewer.SelectedOccurrence().unwrap()._ExprId, x);
    viewer.Update(FrescoAction::SelectRoot(1));
    jeeves_assert_eq!(ctx, viewer.SelectedRoot(), 1);
    jeeves_assert!(ctx, viewer.Layout().is_none());
    jeeves_assert!(ctx, viewer.LayoutError().is_some());
    jeeves_assert!(ctx, viewer.SelectedOccurrence().is_none());
    jeeves_assert_eq!(ctx, viewer.HitTestDoc(1.0, 1.0), u32::MAX);
    viewer.Update(FrescoAction::SelectRoot(0));
    jeeves_assert!(ctx, viewer.Layout().is_some());
    jeeves_assert!(ctx, viewer.LayoutError().is_none());

    let second = app.OpenFrescoDocument(FrescoDocument::CreateExample());
    let third = app.OpenFrescoDocument(FrescoDocument::CreateExample());
    app.close_tab_internal(1);
    jeeves_assert!(ctx, app.Fresco(id).is_some());
    jeeves_assert!(ctx, app.Fresco(second).is_none());
    jeeves_assert!(ctx, app.Fresco(third).is_some());
    jeeves_assert_eq!(ctx, app.FrescoCount(), 2);
    app.close_all_tabs_internal();
    jeeves_assert_eq!(ctx, app.FrescoCount(), 0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FrescoTextMetricsMatchCanvasAndTheme, |ctx| {
    use crate::fascia::math_text::CosmicMathFontMetrics;
    use crate::fascia::math_view::MathColorForPalette;
    use crate::fascia::theme::FasciaTheme;
    use crate::fenst::{IMathFontMetrics, MathColor};
    use crate::silo::USeg;
    use iced::advanced::text::Paragraph as _;

    let metrics = CosmicMathFontMetrics::New();
    let names = ["x", "WideVariable", "\u{3b1}\u{3b2}", "\u{2211} + x"];
    USeg::FromLen(names.len() as u32).Traverse(|i| {
        USeg::FromLen(4).Traverse(|style| {
            let bold = style & 1 != 0;
            let italic = style & 2 != 0;
            let base = metrics.MeasureAtom(names[i as usize], 20.0, bold, italic);
            USeg::FromLen(3).Traverse(|scaleIndex| {
                let scale = [0.5, 1.0, 2.0][scaleIndex as usize];
                let atom = CosmicMathFontMetrics::CanvasText(names[i as usize].to_string(), 20.0 * scale, bold, italic);
                let paragraph = CosmicMathFontMetrics::Paragraph(&atom);
                let baseline = paragraph.buffer().layout_runs().next().unwrap().line_y;
                let measured = metrics.MeasureAtom(names[i as usize], 20.0 * scale, bold, italic);
                jeeves_assert!(ctx, (paragraph.min_width() - measured.width).abs() < 1e-4);
                jeeves_assert!(ctx, (baseline - measured.paragraphBaselineOffset).abs() < 1e-4);
                jeeves_assert!(ctx, (baseline - base.paragraphBaselineOffset * scale).abs() < 0.01);
                jeeves_assert_eq!(ctx, atom.font, CosmicMathFontMetrics::Font(bold, italic));
                jeeves_assert_eq!(ctx, atom.shaping, iced::widget::text::Shaping::Advanced);
            });
        });
    });
    [FasciaTheme::WindowsLight, FasciaTheme::WindowsDark, FasciaTheme::LinuxLight, FasciaTheme::LinuxDark]
        .into_iter().for_each(|theme| {
            let palette = theme.palette();
            jeeves_assert_eq!(ctx, MathColorForPalette(MathColor::Text, palette), palette.text_primary);
            jeeves_assert_eq!(ctx, MathColorForPalette(MathColor::Operator, palette), palette.accent);
            jeeves_assert_eq!(ctx, MathColorForPalette(MathColor::Muted, palette), palette.text_secondary);
        });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, WorkbenchStoreOrdersOwnsAndCancelsPayloads, |ctx| {
    use crate::fascia::document::DocumentStore;
    use crate::fascia::geometry_view::GeometryViewerState;
    use crate::fascia::{PythonConsoleState, SketchViewerState, TabDocument};
    use iced::widget::text_editor;
    use std::sync::atomic::Ordering;

    let sketchToken;
    let geometryToken;
    {
        let mut store = DocumentStore::New();
        store.InsertEditor(TabId(30), text_editor::Content::with_text("last"));
        store.InsertEditor(TabId(10), text_editor::Content::with_text("first"));
        let geometry = GeometryViewerState::default();
        let oldToken = geometry.Cancellation();
        store.InsertGeometry(TabId(20), geometry);
        jeeves_assert_eq!(ctx, store.Entries()[0].0, TabId(10));
        jeeves_assert_eq!(ctx, store.Entries()[1].0, TabId(20));
        jeeves_assert_eq!(ctx, store.Entries()[2].0, TabId(30));
        jeeves_assert!(ctx, store.Sketch(TabId(20)).is_none());

        let replacement = GeometryViewerState::default();
        geometryToken = replacement.Cancellation();
        store.InsertGeometry(TabId(20), replacement);
        jeeves_assert!(ctx, oldToken.load(Ordering::Acquire));
        jeeves_assert!(ctx, !geometryToken.load(Ordering::Acquire));
        jeeves_assert_eq!(ctx, store.Len(), 3);

        let sketch = SketchViewerState::New(None, "job".into(), FasciaTheme::default().palette());
        sketchToken = sketch.job_cancellation.clone();
        store.InsertSketch(TabId(25), sketch);
        let mut console = PythonConsoleState::new();
        console.is_running = true;
        store.InsertConsole(TabId(40), console);
        let removed = store.Remove(TabId(40)).unwrap();
        let TabDocument::PythonConsole(console) = removed else {
            panic!("console expected");
        };
        jeeves_assert!(ctx, !console.is_running);
        let _ = store.Remove(TabId(10));
        jeeves_assert_eq!(ctx, store.Entries()[0].0, TabId(20));
        jeeves_assert_eq!(ctx, store.Entries()[1].0, TabId(25));
        jeeves_assert_eq!(ctx, store.Entries()[2].0, TabId(30));
        jeeves_assert!(ctx, !sketchToken.load(Ordering::Acquire));
    }
    jeeves_assert!(ctx, sketchToken.load(Ordering::Acquire));
    jeeves_assert!(ctx, geometryToken.load(Ordering::Acquire));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, WorkbenchEditorOwnsDirtyState, |ctx| {
    use crate::fascia::IWorkbenchDocument;
    use iced::widget::text_editor;

    let mut app = AppState::new();
    let _ = app.update(AppMessage::NewFile);
    let id = app.tab_manager.active_tab().unwrap().id;
    jeeves_assert_eq!(ctx, app.DocumentCount(), 1);
    jeeves_assert!(ctx, !app.Document(id).unwrap().IsDirty());
    let _ = app.update(AppMessage::EditorAction(text_editor::Action::Edit(text_editor::Edit::Insert('x'))));
    jeeves_assert!(ctx, app.Document(id).unwrap().IsDirty());
    jeeves_assert!(ctx, app.tab_manager.active_tab().unwrap().is_dirty);
    let _ = app.update(AppMessage::SaveCurrentFile);
    jeeves_assert!(ctx, !app.Document(id).unwrap().IsDirty());
    jeeves_assert!(ctx, !app.tab_manager.active_tab().unwrap().is_dirty);
    let _ = app.update(AppMessage::NewSketch);
    let sketchId = app.tab_manager.active_tab().unwrap().id;
    jeeves_assert_eq!(ctx, app.DocumentCount(), 2);
    jeeves_assert!(ctx, app.Editor(sketchId).is_none());
    jeeves_assert!(ctx, app.Sketch(id).is_none());
    jeeves_assert!(ctx, app.Editor(id).unwrap().text().contains('x'));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia,
             WorkbenchRejectsOrphanDuplicateAndMismatchedPayloads,
             |ctx| {
                 use crate::fascia::geometry_view::GeometryViewerState;
                 use crate::fascia::{SketchViewerState, TabDocument};
                 use std::sync::atomic::Ordering;

                 let mut app = AppState::new();
                 let orphan = GeometryViewerState::default();
                 let orphanToken = orphan.Cancellation();
                 jeeves_assert!(ctx,
                                app.SetDocument(TabId(u64::MAX),
                                                TabDocument::Geometry(Box::new(orphan)))
                                   .is_err());
                 jeeves_assert!(ctx, orphanToken.load(Ordering::Acquire));
                 let welcome = app.tab_manager.active_tab().unwrap().id;
                 let wrongKind = GeometryViewerState::default();
                 let wrongToken = wrongKind.Cancellation();
                 jeeves_assert!(ctx,
                                app.SetDocument(welcome,
                                                TabDocument::Geometry(Box::new(wrongKind)))
                                   .is_err());
                 jeeves_assert!(ctx, wrongToken.load(Ordering::Acquire));
                 jeeves_assert_eq!(ctx, app.DocumentCount(), 0);

                 let _ = app.update(AppMessage::NewSketch);
                 let id = app.tab_manager.active_tab().unwrap().id;
                 let originalToken = app.Sketch(id).unwrap().job_cancellation.clone();
                 let candidate = SketchViewerState::New(None, "replacement".into(), app.palette());
                 let candidateToken = candidate.job_cancellation.clone();
                 jeeves_assert!(ctx,
                                app.SetDocument(id, TabDocument::Sketch(Box::new(candidate)))
                                   .is_err());
                 jeeves_assert!(ctx, candidateToken.load(Ordering::Acquire));
                 jeeves_assert!(ctx, !originalToken.load(Ordering::Acquire));
                 jeeves_assert_eq!(ctx, app.DocumentCount(), 1);
             });

//-------------------------------------------------------------------------------------------------

jeeves_test!(
             Fascia,
             WorkbenchCancelledClosePreservesJobsAndLateResultsStayClosed,
             |ctx| {
                 use crate::fascia::TabDocument;
                 use crate::fascia::app::SketchCloseDecision;
                 use crate::fascia::geometry_view::GeometryViewerState;
                 use crate::fascia::sketch_job::SketchJobOutcome;
                 use crate::fleck::SketchPoint;
                 use std::sync::atomic::Ordering;

                 let mut app = AppState::new();
                 let _ = app.update(AppMessage::NewSketch);
                 let sketchId = app.tab_manager.active_tab().unwrap().id;
                 let sketchIndex = app.tab_manager.active_index().unwrap();
                 app.SketchMut(sketchId)
                    .unwrap()
                    .doc
                    .AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(2.0, 1.0))
                    .unwrap();
                 let (generation, sketchToken, snapshot) =
                     app.SketchMut(sketchId).unwrap().BeginJob();
                 let (_, _, geometryId) = app.tab_manager.open_geometry_tab("loading".into());
                 let geometry = GeometryViewerState::default();
                 let geometryToken = geometry.Cancellation();
                 app.SetDocument(geometryId, TabDocument::Geometry(Box::new(geometry)))
                    .unwrap();

                 let _ = app.update(AppMessage::CloseTab(sketchIndex));
                 jeeves_assert!(ctx, !sketchToken.load(Ordering::Acquire));
                 let _ = app.update(AppMessage::ResolveSketchClose(SketchCloseDecision::Cancel));
                 jeeves_assert_eq!(ctx, app.DocumentCount(), 2);
                 jeeves_assert!(ctx, app.Sketch(sketchId).is_some());
                 jeeves_assert!(ctx, !geometryToken.load(Ordering::Acquire));
                 let _ = app.update(AppMessage::CloseTab(sketchIndex));
                 let _ = app.update(AppMessage::ResolveSketchClose(SketchCloseDecision::Discard));
                 jeeves_assert!(ctx, sketchToken.load(Ordering::Acquire));
                 jeeves_assert_eq!(ctx, app.DocumentCount(), 1);
                 let status = app.status_info.message.clone();
                 // Simulate a result already queued before cancellation was observed.
                 sketchToken.store(false, Ordering::Release);
                 let _ = app.update(AppMessage::SketchJobCompleted {
        tab_id: sketchId,
        generation,
        cancellation: sketchToken,
        snapshot_rev: snapshot.revision,
        outcome: SketchJobOutcome::Wireframe(Err("late sketch result".into())),
    });
                 jeeves_assert_eq!(ctx, app.status_info.message, status);
                 jeeves_assert!(ctx, app.Sketch(sketchId).is_none());

                 let geometryIndex =
                     app.tab_manager
                        .tabs()
                        .USeg()
                        .BinarySearch(|at| app.tab_manager.tabs()[at].id.0.cmp(&geometryId.0))
                        .unwrap();
                 let _ = app.update(AppMessage::CloseTab(geometryIndex as usize));
                 jeeves_assert!(ctx, geometryToken.load(Ordering::Acquire));
                 let status = app.status_info.message.clone();
                 geometryToken.store(false, Ordering::Release);
                 let _ =
                     app.update(AppMessage::GeometryPrepared(geometryId,
                                                             geometryToken,
                                                             Err("late geometry result".into())));
                 jeeves_assert_eq!(ctx, app.status_info.message, status);
                 jeeves_assert_eq!(ctx, app.DocumentCount(), 0);

                 let _ = app.update(AppMessage::NewSketch);
                 let sketchId = app.tab_manager.active_tab().unwrap().id;
                 app.SketchMut(sketchId)
                    .unwrap()
                    .doc
                    .AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(1.0, 1.0))
                    .unwrap();
                 let _ = app.update(AppMessage::CloseActiveTab);
                 app.close_all_tabs_internal();
                 let _ = app.update(AppMessage::NewFile);
                 jeeves_assert_eq!(ctx, app.DocumentCount(), 1);
                 jeeves_assert_eq!(ctx, app.EditorCount(), 1);
             }
);

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FrescoViewerTabAndLifecycle, |ctx| {
    use crate::fascia::app::{AppMessage, AppState};
    use crate::fascia::math_view::FrescoAction;
    use crate::fascia::tabs::TabKind;

    let mut app = AppState::new();
    app.close_all_tabs_internal();

    // 1. Open New Math View
    let _ = app.update(AppMessage::NewMathView);
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 1);

    let active = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, active.kind, TabKind::FrescoViewer);
    jeeves_assert_eq!(ctx, active.title, "Math View");
    jeeves_assert_eq!(ctx, app.status_info.language, "Math View");

    let tab_id = active.id;
    jeeves_assert!(ctx, app.Fresco(tab_id).is_some());

    // 2. State Actions: Next Root, Pan, Zoom
    let viewer = app.FrescoMut(tab_id).unwrap();
    jeeves_assert_eq!(ctx, viewer.SelectedRoot(), 0);
    jeeves_assert!(ctx, viewer.RootCount() >= 6);

    viewer.Update(FrescoAction::NextRoot);
    jeeves_assert_eq!(ctx, viewer.SelectedRoot(), 1);

    let old_pan = viewer.Pan();
    viewer.Update(FrescoAction::Pan(20.0, 30.0));
    jeeves_assert_eq!(ctx, viewer.Pan()[0], old_pan[0] + 20.0);
    jeeves_assert_eq!(ctx, viewer.Pan()[1], old_pan[1] + 30.0);

    let old_zoom = viewer.Zoom();
    viewer.Update(FrescoAction::Zoom(1.2, None));
    jeeves_assert!(ctx, (viewer.Zoom() - old_zoom * 1.2).abs() < 1e-4);

    viewer.Update(FrescoAction::ResetView);
    jeeves_assert_eq!(ctx, viewer.Zoom(), 1.0);
    jeeves_assert_eq!(ctx, viewer.Pan(), [40.0, 60.0]);

    // 3. Selection & Hit Testing
    let occ0 = viewer.SelectedOccurrence();
    jeeves_assert!(ctx, occ0.is_none());

    viewer.Update(FrescoAction::SelectOccurrence(0));
    jeeves_assert_eq!(ctx, viewer.SelectedOccurrenceId(), 0);
    jeeves_assert!(ctx, viewer.SelectedOccurrence().is_some());

    // 4. Teardown via close_tab_internal
    let closed = app.close_tab_internal(0);
    jeeves_assert!(ctx, closed.is_some());
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 0);
    jeeves_assert!(ctx, app.Fresco(tab_id).is_none());

    // 5. Open and Close All Tabs
    let _ = app.update(AppMessage::NewMathView);
    let _ = app.update(AppMessage::NewMathView);
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 2);
    jeeves_assert_eq!(ctx, app.FrescoCount(), 2);

    app.close_all_tabs_internal();
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 0);
    jeeves_assert_eq!(ctx, app.FrescoCount(), 0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FrescoInspectorAndThemePaletteAdherence, |ctx| {
    use crate::fascia::math_inspector::ViewMathInspector;
    use crate::fascia::theme::FasciaTheme;
    use crate::fenst::fresco_document::FrescoDocument;
    use crate::fenst::fresco_properties::{FrescoProperties, FrescoTermValue};

    let doc = FrescoDocument::CreateExample();

    let layout = crate::fenst::MathLayoutBuilder::New(&doc, &crate::fenst::MockFontMetrics, 0, 20.0).Build().unwrap();
    let matrixLayout = crate::fenst::MathLayoutBuilder::New(&doc, &crate::fenst::MockFontMetrics, 4, 20.0).Build().unwrap();
    [
        FasciaTheme::WindowsDark,
        FasciaTheme::WindowsLight,
        FasciaTheme::LinuxDark,
        FasciaTheme::LinuxLight,
    ].into_iter().for_each(|theme| {
        let palette = theme.palette();

        // Render inspector with no occurrence selected
        let _elem_empty: iced::Element<'_, ()> = ViewMathInspector(&doc, 0, u32::MAX, None, palette);

        // Render inspector with occurrence selected
        let _elem_sel: iced::Element<'_, ()> =
            ViewMathInspector(&doc, 0, 0, Some(&layout), palette);

        // Render inspector for a tensor root (root index 4 is Matrix_A)
        let _elem_tensor: iced::Element<'_, ()> =
            ViewMathInspector(&doc, 4, 0, Some(&matrixLayout), palette);
    });

    jeeves_assert_eq!(ctx, layout.OccurrenceAt(0).unwrap()._ExprId, doc.RootAt(0).unwrap().PrimaryExprId());
    let properties = FrescoProperties::Read(&doc, 4, matrixLayout.OccurrenceAt(0)).unwrap();
    jeeves_assert_eq!(ctx, properties.Name, "Matrix_A");
    jeeves_assert_eq!(ctx, properties.Shape.unwrap().Rank(), 2);
    let term = properties.Term.unwrap();
    jeeves_assert_eq!(ctx, term.Coordinates.unwrap().to_string(), "[0, 0]");
    jeeves_assert!(ctx, matches!(term.Value, Ok(FrescoTermValue::Variable { name: "A[0,0]", .. })));
    let otherRoot = FrescoProperties::Read(&doc, 0, matrixLayout.OccurrenceAt(0)).unwrap();
    jeeves_assert!(ctx, otherRoot.Term.is_none());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FrescoViewerZoomLimitsInkBoundsAndWheelDelta, |ctx| {
    use crate::fascia::app::AppState;
    use crate::fascia::math_text::CosmicMathFontMetrics;
    use crate::fascia::math_view::{
        FrescoAction, FrescoCanvasInteraction, FrescoCanvasProgram,
    };
    use crate::fenst::{FrescoDocument, FrescoRoot, IMathFontMetrics};
    use crate::fresco::ExprRepos;
    use crate::silo::{Arr, Buff, Stash, USeg};
    use iced::advanced::text::Paragraph as _;
    use iced::mouse;
    use iced::widget::canvas::Program;
    use iced::{Point, Rectangle, Size};

    // 1. Issue 3: Glyph ink bounds vs advance width
    let metrics = CosmicMathFontMetrics::New();
    ["f", "j", "\u{00c1}"].into_iter().for_each(|name| {
        let m = metrics.MeasureAtom(name, 20.0, false, true);
        let atom = CosmicMathFontMetrics::CanvasText(name.to_string(), 20.0, false, true);
        let paragraph = CosmicMathFontMetrics::Paragraph(&atom);
        jeeves_assert!(ctx, (m.width - paragraph.min_width()).abs() < 1e-4);
        let baseline = paragraph.buffer().layout_runs().next().unwrap().line_y;
        let mut fonts = iced::advanced::graphics::text::font_system().write().unwrap();
        let mut swash = cosmic_text::SwashCache::new();
        paragraph.buffer().layout_runs().for_each(|run| {
            run.glyphs.iter().for_each(|glyph| {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                if let Some(image) = swash.get_image(fonts.raw(), physical.cache_key) {
                    let x = physical.x as f32 + image.placement.left as f32;
                    let y = run.line_y + physical.y as f32 - image.placement.top as f32 - baseline;
                    jeeves_assert!(ctx, x >= m.inkBounds.x - 1e-4);
                    jeeves_assert!(ctx, y >= m.inkBounds.y - 1e-4);
                    jeeves_assert!(ctx, x + image.placement.width as f32 <= m.inkBounds.Right() + 1e-4);
                    jeeves_assert!(ctx, y + image.placement.height as f32 <= m.inkBounds.Bottom() + 1e-4);
                }
            });
        });
    });

    // 2. Issue 2: Zoom Out from small fitted zoom should not jump up to 0.02
    let mut app = AppState::new();
    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("w".repeat(100), true);
    let operands = Buff::FromDispenser(100, |_| x);
    let sum = repos.SumCreate(operands.Arr(), Arr::Empty());
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("wide", sum));
    let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    let tab_id = app.OpenFrescoDocument(doc);
    let viewer = app.FrescoMut(tab_id).unwrap();

    // Exercise an actual fitted formula, rather than manufacturing a small zoom.
    viewer.Update(FrescoAction::Resize(320.0, 180.0));
    let initial_zoom = viewer.Zoom();
    jeeves_assert!(ctx, initial_zoom <= 0.02, "Initial zoom set to small scale");

    // Zooming out with factor 0.87
    viewer.Update(FrescoAction::Zoom(0.87, None));
    let zoomed_out = viewer.Zoom();
    jeeves_assert!(
        ctx,
        zoomed_out < initial_zoom,
        "Zooming out must decrease zoom"
    );
    jeeves_assert!(
        ctx,
        zoomed_out < 0.01,
        "Zooming out must not clamp up to 0.02"
    );

    // Zooming in with factor 1.15
    viewer.Update(FrescoAction::Zoom(1.15, None));
    let zoomed_in = viewer.Zoom();
    jeeves_assert!(
        ctx,
        zoomed_in > zoomed_out,
        "Zooming in must increase zoom"
    );

    USeg::FromLen(32).Traverse(|_| {
        let before = viewer.Zoom();
        viewer.Update(FrescoAction::Zoom(0.5, Some([100.0, 80.0])));
        jeeves_assert!(ctx, viewer.Zoom() <= before);
        jeeves_assert!(ctx, viewer.Zoom() >= crate::fascia::math_view::MIN_ZOOM);
        jeeves_assert!(ctx, viewer.Pan()[0].is_finite() && viewer.Pan()[1].is_finite());
    });

    // 3. Issue 6: Horizontal scrolling with zero vertical delta must be ignored
    let palette = crate::fascia::theme::FasciaTheme::WindowsDark.palette();
    let program = FrescoCanvasProgram::New(viewer, palette, |action: FrescoAction| action);
    let mut interaction = FrescoCanvasInteraction::default();
    let bounds = Rectangle::new(Point::ORIGIN, Size::new(800.0, 600.0));
    let cursor = mouse::Cursor::Available(Point::new(100.0, 100.0));

    // Horizontal Lines scroll: y = 0.0, x = 1.0
    let horiz_lines = iced::Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 1.0, y: 0.0 },
    });
    let result = program.update(&mut interaction, &horiz_lines, bounds, cursor);
    jeeves_assert!(ctx, result.is_none(), "Horizontal Lines wheel scroll must be ignored");

    // Horizontal Pixels scroll: y = 0.0, x = 30.0
    let horiz_pixels = iced::Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 30.0, y: 0.0 },
    });
    let result_pix = program.update(&mut interaction, &horiz_pixels, bounds, cursor);
    jeeves_assert!(ctx, result_pix.is_none(), "Horizontal Pixels wheel scroll must be ignored");

    [mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 }, mouse::ScrollDelta::Pixels { x: 0.0, y: -30.0 }]
        .into_iter().for_each(|delta| {
            let event = iced::Event::Mouse(mouse::Event::WheelScrolled { delta });
            let result = program.update(&mut interaction, &event, bounds, cursor).unwrap();
            let Some(FrescoAction::Zoom(factor, Some(anchor))) = result.into_inner().0 else {
                panic!("Vertical scrolling must publish anchored zoom");
            };
            let positive = matches!(delta, mouse::ScrollDelta::Lines { y, .. } if y > 0.0);
            jeeves_assert_eq!(ctx, factor > 1.0, positive);
            jeeves_assert_eq!(ctx, anchor, [100.0, 100.0]);
        });
});

//-------------------------------------------------------------------------------------------------
// Command Registry Definitions and Lookup
jeeves_test!(Fascia, CommandRegistryDefinitionsAndLookup, |ctx| {
    use crate::fascia::command::{CommandId, CommandRegistry};

    let all = CommandRegistry::All();
    jeeves_assert!(ctx, !all.is_empty(), "Command registry must contain registered commands");

    // Well-known commands must be present
    let new_file = CommandRegistry::Get(CommandId::FILE_NEW);
    jeeves_assert!(ctx, new_file.is_some());
    let def = new_file.unwrap();
    jeeves_assert_eq!(ctx, def.Label(), "New File");
    jeeves_assert_eq!(ctx, def.Category(), "File");
    jeeves_assert_eq!(ctx, def.ShortcutDisplay(), Some("Ctrl+N"));

    let undo = CommandRegistry::Get(CommandId::EDIT_UNDO);
    jeeves_assert!(ctx, undo.is_some());
    jeeves_assert_eq!(ctx, undo.unwrap().Label(), "Undo");

    let redo = CommandRegistry::Get(CommandId::EDIT_REDO);
    jeeves_assert!(ctx, redo.is_some());
    jeeves_assert_eq!(ctx, redo.unwrap().Label(), "Redo");

    let sidebar = CommandRegistry::Get(CommandId::VIEW_TOGGLE_SIDEBAR);
    jeeves_assert!(ctx, sidebar.is_some());
    jeeves_assert_eq!(ctx, sidebar.unwrap().ShortcutDisplay(), Some("Ctrl+B"));
});

//-------------------------------------------------------------------------------------------------
// Command Shortcut Matching and Secondary Keys
jeeves_test!(Fascia, CommandShortcutMatchingAndSecondaryKeys, |ctx| {
    use crate::fascia::command::{CommandId, CommandRegistry};
    use iced::keyboard::Modifiers;

    // Ctrl+N -> FILE_NEW
    let match_ctrl_n = CommandRegistry::FindByShortcut("n", Modifiers::CTRL);
    jeeves_assert_eq!(ctx, match_ctrl_n, Some(CommandId::FILE_NEW));

    // Case insensitivity: 'N' -> FILE_NEW
    let match_upper_n = CommandRegistry::FindByShortcut("N", Modifiers::CTRL);
    jeeves_assert_eq!(ctx, match_upper_n, Some(CommandId::FILE_NEW));

    // Ctrl+Shift+N -> FILE_NEW_SKETCH
    let match_ctrl_shift_n = CommandRegistry::FindByShortcut("n", Modifiers::CTRL | Modifiers::SHIFT);
    jeeves_assert_eq!(ctx, match_ctrl_shift_n, Some(CommandId::FILE_NEW_SKETCH));

    // Ctrl+Z -> EDIT_UNDO
    let match_ctrl_z = CommandRegistry::FindByShortcut("z", Modifiers::CTRL);
    jeeves_assert_eq!(ctx, match_ctrl_z, Some(CommandId::EDIT_UNDO));

    // Ctrl+Y (primary) -> EDIT_REDO
    let match_ctrl_y = CommandRegistry::FindByShortcut("y", Modifiers::CTRL);
    jeeves_assert_eq!(ctx, match_ctrl_y, Some(CommandId::EDIT_REDO));

    // Ctrl+Shift+Z (secondary) -> EDIT_REDO
    let match_ctrl_shift_z = CommandRegistry::FindByShortcut("z", Modifiers::CTRL | Modifiers::SHIFT);
    jeeves_assert_eq!(ctx, match_ctrl_shift_z, Some(CommandId::EDIT_REDO));

    // Unregistered key -> None
    let match_none = CommandRegistry::FindByShortcut("k", Modifiers::empty());
    jeeves_assert_eq!(ctx, match_none, None);
});

//-------------------------------------------------------------------------------------------------
// Command Context Enablement Predicates
jeeves_test!(Fascia, CommandContextEnablementPredicates, |ctx| {
    use crate::fascia::command::{
        Always, CanRedo, CanUndo, CommandContext, CommandId, CommandRegistry, RequiresActiveTab,
        RequiresExplorer, RequiresTabs,
    };

    let empty_ctx = CommandContext::default();
    jeeves_assert!(ctx, Always(&empty_ctx));
    jeeves_assert!(ctx, !RequiresActiveTab(&empty_ctx));
    jeeves_assert!(ctx, !RequiresTabs(&empty_ctx));
    jeeves_assert!(ctx, !CanUndo(&empty_ctx));
    jeeves_assert!(ctx, !CanRedo(&empty_ctx));
    jeeves_assert!(ctx, !RequiresExplorer(&empty_ctx));

    // Populated context
    let active_ctx = CommandContext {
        has_active_tab: true,
        is_active_tab_dirty: true,
        tab_count: 2,
        can_save: true,
        can_undo: true,
        can_redo: false,
        is_sidebar_visible: true,
        is_status_bar_visible: true,
        has_visible_roots: true,
        has_runnable_example: true,
        has_active_job: false,
        has_active_fresco: false,
    };
    jeeves_assert!(ctx, RequiresActiveTab(&active_ctx));
    jeeves_assert!(ctx, RequiresTabs(&active_ctx));
    jeeves_assert!(ctx, CanUndo(&active_ctx));
    jeeves_assert!(ctx, !CanRedo(&active_ctx));
    jeeves_assert!(ctx, RequiresExplorer(&active_ctx));

    // Verify registry predicates directly
    jeeves_assert!(ctx, !CommandRegistry::IsAvailable(CommandId::EDIT_UNDO, &empty_ctx));
    jeeves_assert!(ctx, CommandRegistry::IsAvailable(CommandId::EDIT_UNDO, &active_ctx));
    jeeves_assert!(ctx, !CommandRegistry::IsAvailable(CommandId::EDIT_REDO, &active_ctx));
    jeeves_assert!(ctx, CommandRegistry::IsAvailable(CommandId::FILE_NEW, &empty_ctx));
});

//-------------------------------------------------------------------------------------------------
// Legacy Action to Command Mapping Parity
jeeves_test!(Fascia, LegacyActionToCommandMappingParity, |ctx| {
    use crate::fascia::command::CommandId;
    use crate::fascia::{FasciaTheme, MenuAction, ToolBarAction};

    // MenuAction 100% mapping check
    jeeves_assert_eq!(ctx, MenuAction::NewFile.ToCommand(), Some(CommandId::FILE_NEW));
    jeeves_assert_eq!(ctx, MenuAction::NewSketch.ToCommand(), Some(CommandId::FILE_NEW_SKETCH));
    jeeves_assert_eq!(ctx, MenuAction::NewMathView.ToCommand(), Some(CommandId::FILE_NEW_MATH));
    jeeves_assert_eq!(ctx, MenuAction::OpenFile.ToCommand(), Some(CommandId::FILE_OPEN));
    jeeves_assert_eq!(ctx, MenuAction::OpenFolder.ToCommand(), Some(CommandId::FOLDER_OPEN));
    jeeves_assert_eq!(ctx, MenuAction::SaveFile.ToCommand(), Some(CommandId::FILE_SAVE));
    jeeves_assert_eq!(ctx, MenuAction::CloseTab.ToCommand(), Some(CommandId::TAB_CLOSE));
    jeeves_assert_eq!(ctx, MenuAction::CloseAllTabs.ToCommand(), Some(CommandId::TAB_CLOSE_ALL));
    jeeves_assert_eq!(ctx, MenuAction::Exit.ToCommand(), Some(CommandId::APP_EXIT));
    jeeves_assert_eq!(ctx, MenuAction::Undo.ToCommand(), Some(CommandId::EDIT_UNDO));
    jeeves_assert_eq!(ctx, MenuAction::Redo.ToCommand(), Some(CommandId::EDIT_REDO));
    jeeves_assert_eq!(ctx, MenuAction::Cut.ToCommand(), Some(CommandId::EDIT_CUT));
    jeeves_assert_eq!(ctx, MenuAction::Copy.ToCommand(), Some(CommandId::EDIT_COPY));
    jeeves_assert_eq!(ctx, MenuAction::Paste.ToCommand(), Some(CommandId::EDIT_PASTE));
    jeeves_assert_eq!(ctx, MenuAction::SelectAll.ToCommand(), Some(CommandId::EDIT_SELECT_ALL));
    jeeves_assert_eq!(ctx, MenuAction::ToggleSidebar.ToCommand(), Some(CommandId::VIEW_TOGGLE_SIDEBAR));
    jeeves_assert_eq!(ctx, MenuAction::ToggleStatusBar.ToCommand(), Some(CommandId::VIEW_TOGGLE_STATUS_BAR));
    jeeves_assert_eq!(ctx, MenuAction::ToggleBottomPanel.ToCommand(), Some(CommandId::VIEW_TOGGLE_BOTTOM_PANEL));
    jeeves_assert_eq!(ctx, MenuAction::ToggleProperties.ToCommand(), Some(CommandId::VIEW_TOGGLE_PROPERTIES));
    jeeves_assert_eq!(ctx, MenuAction::ToggleExplorerFilesystem.ToCommand(), Some(CommandId::VIEW_TOGGLE_EXPLORER_FS));
    jeeves_assert_eq!(ctx, MenuAction::ToggleExplorerSettings.ToCommand(), Some(CommandId::VIEW_TOGGLE_EXPLORER_SETTINGS));
    jeeves_assert_eq!(ctx, MenuAction::OpenExplorer.ToCommand(), Some(CommandId::VIEW_OPEN_EXPLORER));
    jeeves_assert_eq!(ctx, MenuAction::OpenSearch.ToCommand(), Some(CommandId::VIEW_OPEN_SEARCH));
    jeeves_assert_eq!(ctx, MenuAction::OpenSettings.ToCommand(), Some(CommandId::VIEW_OPEN_SETTINGS));
    jeeves_assert_eq!(ctx, MenuAction::OpenPythonConsole.ToCommand(), Some(CommandId::VIEW_OPEN_PYTHON_CONSOLE));
    jeeves_assert_eq!(ctx, MenuAction::OpenOutput.ToCommand(), Some(CommandId::VIEW_OPEN_OUTPUT));
    jeeves_assert_eq!(ctx, MenuAction::RunExample.ToCommand(), Some(CommandId::RUN_EXAMPLE));
    jeeves_assert_eq!(ctx, MenuAction::StopJob.ToCommand(), Some(CommandId::RUN_STOP));
    jeeves_assert_eq!(ctx, MenuAction::SelectTheme(FasciaTheme::WindowsDark).ToCommand(), Some(CommandId::THEME_SELECT_WINDOWS_DARK));
    jeeves_assert_eq!(ctx, MenuAction::SelectTheme(FasciaTheme::WindowsLight).ToCommand(), Some(CommandId::THEME_SELECT_WINDOWS_LIGHT));
    jeeves_assert_eq!(ctx, MenuAction::SelectTheme(FasciaTheme::LinuxDark).ToCommand(), Some(CommandId::THEME_SELECT_LINUX_DARK));
    jeeves_assert_eq!(ctx, MenuAction::SelectTheme(FasciaTheme::LinuxLight).ToCommand(), Some(CommandId::THEME_SELECT_LINUX_LIGHT));
    jeeves_assert_eq!(ctx, MenuAction::SelectTheme(FasciaTheme::VsCodeDark).ToCommand(), Some(CommandId::THEME_SELECT_VSCODE_DARK));
    jeeves_assert_eq!(ctx, MenuAction::About.ToCommand(), Some(CommandId::HELP_ABOUT));
    jeeves_assert_eq!(ctx, MenuAction::Documentation.ToCommand(), Some(CommandId::HELP_DOCUMENTATION));

    // ToolBarAction 100% mapping check
    jeeves_assert_eq!(ctx, ToolBarAction::NewFile.ToCommand(), CommandId::FILE_NEW);
    jeeves_assert_eq!(ctx, ToolBarAction::NewSketch.ToCommand(), CommandId::FILE_NEW_SKETCH);
    jeeves_assert_eq!(ctx, ToolBarAction::OpenFile.ToCommand(), CommandId::FILE_OPEN);
    jeeves_assert_eq!(ctx, ToolBarAction::SaveFile.ToCommand(), CommandId::FILE_SAVE);
    jeeves_assert_eq!(ctx, ToolBarAction::Undo.ToCommand(), CommandId::EDIT_UNDO);
    jeeves_assert_eq!(ctx, ToolBarAction::Redo.ToCommand(), CommandId::EDIT_REDO);
    jeeves_assert_eq!(ctx, ToolBarAction::ToggleSidebar.ToCommand(), CommandId::VIEW_TOGGLE_SIDEBAR);
    jeeves_assert_eq!(ctx, ToolBarAction::ToggleTheme.ToCommand(), CommandId::THEME_TOGGLE);
    jeeves_assert_eq!(ctx, ToolBarAction::OpenSettings.ToCommand(), CommandId::VIEW_OPEN_SETTINGS);
});

//-------------------------------------------------------------------------------------------------
// AppState Command Dispatch Lifecycle
jeeves_test!(Fascia, AppStateCommandDispatchLifecycle, |ctx| {
    use crate::fascia::command::CommandId;
    use crate::fascia::{AppMessage, AppState};

    let mut app = AppState::new();
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 1); // Welcome tab

    // Dispatch CommandId::FILE_NEW
    let _ = app.update(AppMessage::Command(CommandId::FILE_NEW));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 2);
    jeeves_assert_eq!(ctx, app.status_info.message, "Created new file");

    // Dispatch CommandId::VIEW_TOGGLE_SIDEBAR
    let initial_sidebar = app.show_sidebar;
    let _ = app.update(AppMessage::Command(CommandId::VIEW_TOGGLE_SIDEBAR));
    jeeves_assert_eq!(ctx, app.show_sidebar, !initial_sidebar);
    let _ = app.update(AppMessage::Command(CommandId::VIEW_TOGGLE_SIDEBAR));
    jeeves_assert_eq!(ctx, app.show_sidebar, initial_sidebar);

    // Dispatch CommandId::TAB_CLOSE
    let _ = app.update(AppMessage::Command(CommandId::TAB_CLOSE));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 1);
});

//-------------------------------------------------------------------------------------------------
// Decoupled Example Tree Traversal without execution
jeeves_test!(Fascia, ExampleTreeExpansionDoesNotExecute, |ctx| {
    use crate::fenst::example::{ExampleItemXplr, XplrExample};
    use crate::fenst::xplr::{BranchXplr, Xplr};

    let all = XplrExample::Registered();
    jeeves_assert!(ctx, !all.IsEmpty(), "Registered examples must not be empty");

    let first_ex = all[0];
    let node = ExampleItemXplr::New(first_ex);

    // Prior to explicit execution, an example item presents as a runnable leaf
    jeeves_assert_eq!(ctx, node.HasExecuted(), false);
    jeeves_assert_eq!(ctx, node.IsLeaf(), true);

    // Reading description or metadata must NOT trigger execution
    let desc = node.Description();
    jeeves_assert!(ctx, desc.contains("Ready to run"));
    jeeves_assert_eq!(ctx, node.HasExecuted(), false);

    // Child count before execution is 0
    let child_count = node.ChildCount().unwrap();
    jeeves_assert_eq!(ctx, child_count, 0);
    jeeves_assert_eq!(ctx, node.HasExecuted(), false);

    // Explicit execution triggers Run()
    let executed = node.EnsureExecuted();
    jeeves_assert!(ctx, executed.is_ok());
    jeeves_assert_eq!(ctx, node.HasExecuted(), true);
    jeeves_assert!(ctx, node.Description().contains("Passed") || node.Description().contains("Failed"));
});

//-------------------------------------------------------------------------------------------------
// Output Store Diagnostics, Job Tracking and Result Links
jeeves_test!(Fascia, OutputStoreJobLifecycleAndLinks, |ctx| {
    use crate::fascia::output::{DiagnosticSeverity, JobStatus, OutputStore};

    let mut store = OutputStore::New();
    jeeves_assert_eq!(ctx, store.Entries().Len(), 0);
    jeeves_assert_eq!(ctx, store.ErrorCount(), 0);
    jeeves_assert_eq!(ctx, store.WarningCount(), 0);
    jeeves_assert!(ctx, store.ActiveJob().is_none());

    // Logging diagnostics
    store.Log(DiagnosticSeverity::Info, "Build", "Compilation initialized");
    store.Log(DiagnosticSeverity::Warning, "Linter", "Unused variable found");
    store.Log(DiagnosticSeverity::Error, "Simulation", "Assertion violated at cycle 42");

    jeeves_assert_eq!(ctx, store.Entries().Len(), 3);
    jeeves_assert_eq!(ctx, store.ErrorCount(), 1);
    jeeves_assert_eq!(ctx, store.WarningCount(), 1);

    // Job lifecycle: Start -> Progress -> Complete with Link
    let job_id = store.StartJob("Waveform Analysis", Some("example://Fenst/FilesystemExplorer".to_string()));
    jeeves_assert_eq!(ctx, store.Jobs().Len(), 1);
    jeeves_assert!(ctx, store.ActiveJob().is_some());
    jeeves_assert_eq!(ctx, store.ActiveJob().unwrap().id, job_id);
    jeeves_assert_eq!(ctx, store.ActiveJob().unwrap().status, JobStatus::Pending);

    // Update progress
    store.UpdateJobProgress(job_id, 0.5, "Solving nets");
    let active = store.ActiveJob().unwrap();
    match &active.status {
        JobStatus::Running { progress, stage } => {
            jeeves_assert_eq!(ctx, *progress, 0.5);
            jeeves_assert_eq!(ctx, stage, "Solving nets");
        }
        _ => panic!("Expected JobStatus::Running"),
    }

    // Complete job
    store.CompleteJob(job_id, "Analysis passed 100%", Some("example://Fenst/FilesystemExplorer".to_string()));
    jeeves_assert!(ctx, store.ActiveJob().is_none());
    let job_rec = store.GetJob(job_id).unwrap();
    jeeves_assert!(ctx, job_rec.status.IsTerminal());
    jeeves_assert!(ctx, job_rec.ended_at.is_some());

    // Verify completion entry has result link
    let last_entry = &store.Entries()[store.Entries().Len() - 1];
    jeeves_assert_eq!(ctx, last_entry.link_uri, Some("example://Fenst/FilesystemExplorer".to_string()));

    // Cancel job lifecycle
    let job2_id = store.StartJob("Long Job", None);
    jeeves_assert!(ctx, store.ActiveJob().is_some());
    store.CancelJob(job2_id);
    jeeves_assert!(ctx, store.ActiveJob().is_none());
    jeeves_assert_eq!(ctx, store.GetJob(job2_id).unwrap().status, JobStatus::Cancelled);

    // Store clear
    store.Clear();
    jeeves_assert_eq!(ctx, store.Entries().Len(), 0);
    jeeves_assert_eq!(ctx, store.ErrorCount(), 0);
    jeeves_assert_eq!(ctx, store.WarningCount(), 0);
});

//-------------------------------------------------------------------------------------------------
// AppState Output View, Example Execution and Result Navigation Integration
jeeves_test!(Fascia, AppStateExampleRunAndOutputLinkIntegration, |ctx| {
    use crate::fascia::bottom_tray::BottomTab;
    use crate::fascia::command::CommandId;
    use crate::fascia::output::JobStatus;
    use crate::fascia::tabs::TabKind;
    use crate::fascia::{AppMessage, AppState};

    let mut app = AppState::new();

    // 1. Open Output View via Command
    let _ = app.update(AppMessage::Command(CommandId::VIEW_OPEN_OUTPUT));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 1);
    jeeves_assert!(ctx, app.show_bottom_tray);
    jeeves_assert_eq!(ctx, app.active_bottom_tab, BottomTab::Output);

    // Run is disabled without an exact registered target.
    let _ = app.update(AppMessage::Command(CommandId::RUN_EXAMPLE));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 0);
    app.explorer.selected_path = Some(std::path::PathBuf::from(
        "example://Fenst/XplrExampleProtocolDemo/non-runnable-child"));
    let _ = app.update(AppMessage::Command(CommandId::RUN_EXAMPLE));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 0);
    app.explorer.selected_path = Some(std::path::PathBuf::from(
        "example://Fenst/XplrExampleProtocolDemo"));
    let _ = app.update(AppMessage::Command(CommandId::RUN_EXAMPLE));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 1);
    let job_id = app.output.Jobs()[0].id;

    // 3. Complete job with a result link
    app.output.CompleteJob(job_id, "Simulation succeeded", Some("example://Fenst/XplrExampleProtocolDemo".to_string()));
    jeeves_assert_eq!(ctx, app.output.GetJob(job_id).unwrap().status.IsTerminal(), true);

    // Registered Fresco result links open directly in Content-Pane MathView.
    let _ = app.update(AppMessage::OpenOutputLink("example://Fresco/SymbolicParsingAndDag".to_string()));
    let new_tab = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, new_tab.kind, TabKind::FrescoViewer);

    // Stop is disabled for the existing non-cancellable runner.
    let job2 = app.output.StartJob("Running long task", None);
    jeeves_assert_eq!(ctx, app.output.ActiveJob().unwrap().id, job2);
    let _ = app.update(AppMessage::Command(CommandId::RUN_STOP));
    jeeves_assert_eq!(ctx, app.output.ActiveJob().unwrap().id, job2);
    jeeves_assert_eq!(ctx, app.output.GetJob(job2).unwrap().status, JobStatus::Pending);
});

//-------------------------------------------------------------------------------------------------
// Properties Pane Target Inspection and Pinning Lifecycle
jeeves_test!(Fascia, PropertiesStateTargetInspectionAndPinning, |ctx| {
    use crate::fascia::properties::{InspectedTarget, PropertiesState};
    use std::path::Path;

    let mut state = PropertiesState::New();
    jeeves_assert_eq!(ctx, state.Target(), &InspectedTarget::None);
    jeeves_assert_eq!(ctx, state.IsPinned(), false);
    jeeves_assert_eq!(ctx, state.Breadcrumb(), "No selection");

    // Inspect file
    state.InspectFile(Path::new("c:/test/main.rs"), 1024, false);
    match state.Target() {
        InspectedTarget::File { name, size, is_dir, extension, .. } => {
            jeeves_assert_eq!(ctx, name, "main.rs");
            jeeves_assert_eq!(ctx, *size, 1024);
            jeeves_assert_eq!(ctx, *is_dir, false);
            jeeves_assert_eq!(ctx, extension, "rs");
        }
        _ => panic!("Expected InspectedTarget::File"),
    }

    // Inspect Fresco expression
    state.InspectFresco("Matrix_A", "fresco://Math/Matrix_A", "A_{ij} * B_{jk}", Some("Matrix [4 × 4]".to_string()), Some("A_{11}".to_string()));
    match state.Target() {
        InspectedTarget::FrescoExpr { name, path, formula, tensor_shape, selected_term, .. } => {
            jeeves_assert_eq!(ctx, name, "Matrix_A");
            jeeves_assert_eq!(ctx, path, "fresco://Math/Matrix_A");
            jeeves_assert_eq!(ctx, formula, "A_{ij} * B_{jk}");
            jeeves_assert_eq!(ctx, tensor_shape.as_deref(), Some("Matrix [4 × 4]"));
            jeeves_assert_eq!(ctx, selected_term.as_deref(), Some("A_{11}"));
        }
        _ => panic!("Expected InspectedTarget::FrescoExpr"),
    }

    // Pinning prevents overwrite
    state.SetPinned(true);
    jeeves_assert_eq!(ctx, state.IsPinned(), true);
    state.InspectFile(Path::new("c:/another/file.txt"), 200, false);
    // Target must still be the pinned FrescoExpr!
    jeeves_assert!(ctx, matches!(state.Target(), InspectedTarget::FrescoExpr { .. }));

    // Unpinning allows overwrite
    state.TogglePinned();
    jeeves_assert_eq!(ctx, state.IsPinned(), false);
    state.InspectFile(Path::new("c:/another/file.txt"), 200, false);
    jeeves_assert!(ctx, matches!(state.Target(), InspectedTarget::File { .. }));

    // Clear
    state.Clear();
    jeeves_assert_eq!(ctx, state.Target(), &InspectedTarget::None);
});

//-------------------------------------------------------------------------------------------------
// Bottom Tray Toggle and Tab Switching
jeeves_test!(Fascia, BottomTrayToggleAndTabSwitching, |ctx| {
    use crate::fascia::bottom_tray::{BottomTab, BottomTrayAction};
    use crate::fascia::command::CommandId;
    use crate::fascia::{AppMessage, AppState};

    let mut app = AppState::new();
    jeeves_assert_eq!(ctx, app.show_bottom_tray, false);
    jeeves_assert_eq!(ctx, app.active_bottom_tab, BottomTab::Output);

    // Toggle bottom tray via command
    let _ = app.update(AppMessage::Command(CommandId::VIEW_TOGGLE_BOTTOM_PANEL));
    jeeves_assert_eq!(ctx, app.show_bottom_tray, true);
    jeeves_assert_eq!(ctx, app.status_info.message, "Bottom panel shown");

    // Switch to Python Console tab
    let _ = app.update(AppMessage::SelectBottomTab(BottomTab::PythonConsole));
    jeeves_assert_eq!(ctx, app.active_bottom_tab, BottomTab::PythonConsole);

    // Clear affects only the selected tray tab.
    app.output.Log(crate::fascia::output::DiagnosticSeverity::Info, "Test", "Keep this entry");
    let _ = app.update(AppMessage::BottomTray(BottomTrayAction::Clear));
    jeeves_assert_eq!(ctx, app.output.Entries().Len(), 1);
    jeeves_assert_eq!(ctx, app.console.history.len(), 0);
    let _ = app.update(AppMessage::SelectBottomTab(BottomTab::Output));
    let _ = app.update(AppMessage::BottomTray(BottomTrayAction::Clear));
    jeeves_assert_eq!(ctx, app.output.Entries().Len(), 0);

    // Bottom tray action Close
    let _ = app.update(AppMessage::BottomTray(BottomTrayAction::Close));
    jeeves_assert_eq!(ctx, app.show_bottom_tray, false);
});

//-------------------------------------------------------------------------------------------------
// Top Bar Pane Toggles and Shell Layout Assembly
jeeves_test!(Fascia, TopBarPaneTogglesAndShellLayout, |ctx| {
    use crate::fascia::command::CommandId;
    use crate::fascia::{AppMessage, AppState};

    let mut app = AppState::new();
    jeeves_assert_eq!(ctx, app.show_properties, true);
    jeeves_assert_eq!(ctx, app.show_bottom_tray, false);

    // Toggle Properties panel
    let _ = app.update(AppMessage::Command(CommandId::VIEW_TOGGLE_PROPERTIES));
    jeeves_assert_eq!(ctx, app.show_properties, false);
    jeeves_assert_eq!(ctx, app.status_info.message, "Properties panel hidden");

    let _ = app.update(AppMessage::Command(CommandId::VIEW_TOGGLE_PROPERTIES));
    jeeves_assert_eq!(ctx, app.show_properties, true);

    // Toggle Bottom panel
    let _ = app.update(AppMessage::Command(CommandId::VIEW_TOGGLE_BOTTOM_PANEL));
    jeeves_assert_eq!(ctx, app.show_bottom_tray, true);

    // View construction must succeed with all panels active
    let _view_element = app.view();
});

//-------------------------------------------------------------------------------------------------
// Independent Explorer Selection Updates Properties without Tab Switching
jeeves_test!(Fascia, IndependentExplorerSelectionUpdatesProperties, |ctx| {
    use crate::fascia::explorer::ExplorerAction;
    use crate::fascia::properties::InspectedTarget;
    use crate::fascia::tabs::TabKind;
    use crate::fascia::{AppMessage, AppState};
    use std::path::PathBuf;

    let mut app = AppState::new();
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 1);
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::Welcome);

    // Select an example node in Explorer without opening it
    let ex_path = PathBuf::from("example://Fenst/XplrExampleProtocolDemo");
    let _ = app.update(AppMessage::Explorer(ExplorerAction::SelectNode(ex_path)));

    // Active tab must still be Welcome! (not replaced or switched)
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), 1);
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::Welcome);

    // Properties pane must now inspect the selected example
    match app.properties.Target() {
        InspectedTarget::Example { uri, suite, name, .. } => {
            jeeves_assert_eq!(ctx, uri, "example://Fenst/XplrExampleProtocolDemo");
            jeeves_assert_eq!(ctx, suite, "Fenst");
            jeeves_assert_eq!(ctx, name, "XplrExampleProtocolDemo");
        }
        _ => panic!("Expected InspectedTarget::Example in Properties"),
    }

    // Breadcrumb reflects the inspected target
    jeeves_assert_eq!(ctx, app.properties.Breadcrumb(), "example://Fenst/XplrExampleProtocolDemo");
});

//-------------------------------------------------------------------------------------------------
// Golden Workflow 1: Fresco Symbolic Expression Inspection and Selection Propagation
jeeves_test!(Fascia, FrescoExpressionSelectionPropagatesToPropertiesAndPython, |ctx| {
    use crate::fascia::bottom_tray::BottomTab;
    use crate::fascia::math_view::FrescoAction;
    use crate::fascia::properties::{InspectedTarget, PropertiesAction};
    use crate::fascia::tabs::TabKind;
    use crate::fascia::{AppMessage, AppState};
    use crate::fenst::fresco_resource::FRESCO_EXAMPLE_URI;

    let mut app = AppState::new();

    // 1. Open the typed Math View example from the Explorer.
    let resource = std::path::PathBuf::from(FRESCO_EXAMPLE_URI);
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(resource.clone())));
    let active_tab = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, active_tab.kind, TabKind::FrescoViewer);
    let tab_id = active_tab.id;

    let viewer = app.Fresco(tab_id).expect("Fresco viewer must be present");
    jeeves_assert_eq!(ctx, viewer.SelectedRoot(), 0);
    jeeves_assert_eq!(ctx, viewer.SelectedRootName(), "QuadraticRoot");

    // 2. Select Root 4: Matrix_A (2x2 Matrix)
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::SelectRoot(4)));
    let viewer = app.Fresco(tab_id).unwrap();
    jeeves_assert_eq!(ctx, viewer.SelectedRoot(), 4);
    jeeves_assert_eq!(ctx, viewer.SelectedRootName(), "Matrix_A");

    // Properties pane should now reflect Matrix_A
    match app.properties.Target() {
        InspectedTarget::FrescoExpr { name, tensor_shape, .. } => {
            jeeves_assert_eq!(ctx, name, "Matrix_A");
            jeeves_assert_eq!(ctx, tensor_shape, &Some("Matrix [2 × 2]".to_string()));
        }
        _ => panic!("Expected InspectedTarget::FrescoExpr in Properties"),
    }

    // 3. Select occurrence #0 (first matrix element)
    let occ = viewer.Layout().and_then(|l| l.OccurrenceAt(0));
    jeeves_assert!(ctx, occ.is_some());
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::SelectOccurrence(0)));

    // Properties pane should now reflect occurrence #0 with coordinates [0, 0]
    match app.properties.Target() {
        InspectedTarget::FrescoExpr { name, tensor_shape, selected_term, .. } => {
            jeeves_assert_eq!(ctx, name, "Matrix_A");
            jeeves_assert_eq!(ctx, tensor_shape, &Some("Matrix [2 × 2]".to_string()));
            let term = selected_term.as_ref().expect("selected_term must be present");
            jeeves_assert!(ctx, term.contains("Occurrence #0"));
            jeeves_assert!(ctx, term.contains("[0, 0]"));
        }
        _ => panic!("Expected InspectedTarget::FrescoExpr with selected term"),
    }

    // 4. "Use in Python" generates snippet in Python console
    let snippet = app.properties.FrescoPythonSnippet().expect("Selected Fresco resource snippet");
    jeeves_assert_eq!(ctx, snippet,
        "trellis.inspect(\"example://Fresco/MathView\", root=\"Matrix_A\", coordinates=[0, 0])\n");
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(resource)));
    jeeves_assert_eq!(ctx, app.FrescoCount(), 1);
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().id, tab_id);
    let reopenedSnippet = app.properties.FrescoPythonSnippet();
    jeeves_assert_eq!(ctx, reopenedSnippet.as_deref(), Some(snippet.as_str()));
    #[cfg(feature = "python")]
    {
        let engine = app.console.engine.as_ref().expect("Python runtime");
        let result = engine.execute_line(snippet.trim_end());
        jeeves_assert!(ctx, !result.is_error);
        jeeves_assert!(ctx, result.output.contains("Var(A[0,0])"));
    }
    let _ = app.update(AppMessage::Properties(PropertiesAction::UseInPython(snippet.to_string())));

    jeeves_assert_eq!(ctx, app.show_bottom_tray, true);
    jeeves_assert_eq!(ctx, app.active_bottom_tab, BottomTab::PythonConsole);
    jeeves_assert_eq!(ctx, app.console.input_line, snippet);
});

//-------------------------------------------------------------------------------------------------
// Golden Workflow 2: Rube Digital Simulation, Output Job, Waveform Viewer, and Cask2D Inspection
jeeves_test!(Fascia, RubeCircuitSimulationJobAndWaveformResultLink, |ctx| {
    use crate::fascia::cask_view::Cask2dAction;
    use crate::fascia::explorer::ExplorerAction;
    use crate::fascia::output::JobStatus;
    use crate::fascia::properties::InspectedTarget;
    use crate::fascia::tabs::TabKind;
    use crate::fascia::{AppMessage, AppState};
    use crate::fenst::circuit_layout::Cask2dPinNode;
    use crate::fenst::{Point, PortDirection, Rect};
    use std::path::PathBuf;

    let mut app = AppState::new();

    // 1. Static selection in Explorer inspects module ports and instance counts without running
    let rube_uri = "example://Rube/DaddaMultiplier4x4";
    app.properties.InspectPath(&PathBuf::from(rube_uri));
    match app.properties.Target() {
        InspectedTarget::Circuit { name, path, ports, submodules, .. } => {
            jeeves_assert_eq!(ctx, name, "DaddaMultiplier4x4");
            jeeves_assert_eq!(ctx, path, rube_uri);
            jeeves_assert_eq!(ctx, *ports, 16);
            jeeves_assert_eq!(ctx, *submodules, 28);
        }
        _ => panic!("Expected InspectedTarget::Circuit for DaddaMultiplier4x4"),
    }

    // 2. Standalone Dadda recording job publishes a VcdViewer link in OutputStore
    let _ = app.LaunchDaddaRecording(None, crate::fenst::rube_resource::DADDA_STIMULUS.as_slice().into());
    let job = app.output.ActiveJob().expect("Runner job must be active");
    jeeves_assert_eq!(ctx, job.title, "Simulate Dadda multiplier");
    jeeves_assert!(ctx, !job.status.IsTerminal());
    let job_id = job.id;

    let result_link = format!("waveform://job/{}", job_id.0);
    let result = WaitForDaddaResult(&mut app, job_id);
    let _ = app.update(AppMessage::HeistEvent(result.clone()));
    let entries = app.output.Entries().Len();
    let _ = app.update(AppMessage::HeistEvent(result));
    jeeves_assert_eq!(ctx, app.output.Entries().Len(), entries);
    DrainHeistJob(&mut app, job_id);

    let record = app.output.GetJob(job_id).expect("Job record must exist");
    match &record.status {
        JobStatus::Completed { summary, result_uri } => {
            jeeves_assert!(ctx, summary.contains("waveform"));
            jeeves_assert_eq!(ctx, result_uri, &Some(result_link.clone()));
        }
        _ => panic!("Expected JobStatus::Completed"),
    }

    // 3. Click Output result link opens Waveform viewer tab
    let _ = app.update(AppMessage::OpenOutputLink(result_link.clone()));
    let active_tab = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, active_tab.kind, TabKind::VcdViewer);
    let waveform = app.Waveform(active_tab.id).expect("Waveform viewer must be loaded");
    jeeves_assert!(ctx, waveform.Model().SignalCount() >= 4);
    let waveformId = active_tab.id;
    let _ = app.update(AppMessage::OpenOutputLink(result_link));
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().id, waveformId);

    // 4. Open Cask 2D schematic for the circuit
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenCask2d(PathBuf::from(rube_uri))));
    let cask_tab = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, cask_tab.kind, TabKind::Cask2dViewer);
    let cask_id = cask_tab.id;

    // Inspect pin selection propagation to Properties
    let pin = Cask2dPinNode::New(
        "Dadda4x4",
        "in_a[0]",
        PortDirection::In,
        Rect { x: 0.0, y: 0.0, width: 8.0, height: 8.0 },
        Point { x: 4.0, y: 4.0 },
        "net_a0",
    );
    let _ = app.update(AppMessage::Cask2d(cask_id, Cask2dAction::SelectPin(Some(pin))));
    match app.properties.Target() {
        InspectedTarget::Custom { title, breadcrumb, fields } => {
            jeeves_assert_eq!(ctx, title, "Circuit Pin");
            jeeves_assert_eq!(ctx, breadcrumb, "Dadda4x4::in_a[0]");
            jeeves_assert!(ctx, fields.iter().any(|(k, v)| k == "Net" && v == "net_a0"));
        }
        _ => panic!("Expected InspectedTarget::Custom for selected pin"),
    }

    // Inspect net selection propagation to Properties
    let _ = app.update(AppMessage::Cask2d(cask_id, Cask2dAction::SelectPin(None)));
    let _ = app.update(AppMessage::Cask2d(cask_id, Cask2dAction::SelectNet(Some("prod[7:0]".to_string()))));
    match app.properties.Target() {
        InspectedTarget::Custom { title, breadcrumb, fields } => {
            jeeves_assert_eq!(ctx, title, "Circuit Net");
            jeeves_assert_eq!(ctx, breadcrumb, "net://prod[7:0]");
            jeeves_assert!(ctx, fields.iter().any(|(k, v)| k == "Net Name" && v == "prod[7:0]"));
        }
        _ => panic!("Expected InspectedTarget::Custom for selected net"),
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, BottomTrayConsoleSessionSurvivalAndDirectRouting, |ctx| {
    use crate::fascia::bottom_tray::{BottomTab, BottomTrayAction};
    use crate::fascia::command::CommandId;
    #[cfg(feature = "python")]
    use crate::fascia::python_console::ConsoleExecutionResult;
    use crate::fascia::python_console::PythonConsoleAction;

    let mut app = AppState::new();
    let initial_active = app.tab_manager.active_tab().unwrap().id;

    // 1. Reveal Python Console in bottom tray via Command / Menu
    let _ = app.update(AppMessage::Command(CommandId::VIEW_OPEN_PYTHON_CONSOLE));
    jeeves_assert!(ctx, app.show_bottom_tray);
    jeeves_assert_eq!(ctx, app.active_bottom_tab, BottomTab::PythonConsole);
    // Center tab remains undisturbed
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().id, initial_active);

    // 2. Direct routing via TabId(0) (as sent by bottom tray)
    let tray_tab = TabId(0);
    jeeves_assert!(ctx, app.Console(tray_tab).is_some());
    let _ = app.update(AppMessage::PythonConsole(tray_tab, PythonConsoleAction::InputChanged("x = 42".to_string())));
    jeeves_assert_eq!(ctx, app.Console(tray_tab).unwrap().input_line, "x = 42");
    jeeves_assert_eq!(ctx, app.console.input_line, "x = 42");

    // 3. Submit execution via TabId(0)
    let _ = app.update(AppMessage::PythonConsole(tray_tab, PythonConsoleAction::Submit));
    #[cfg(feature = "python")]
    {
        jeeves_assert!(ctx, app.console.is_running);
        let result = ConsoleExecutionResult {
            output: "".to_string(),
            is_error: false,
            needs_more_input: false,
        };
        let _ = app.update(AppMessage::PythonConsoleExecuted(tray_tab, result));
        jeeves_assert!(ctx, !app.console.is_running);
    }
    #[cfg(not(feature = "python"))]
    {
        jeeves_assert!(ctx, !app.console.is_running);
        jeeves_assert_eq!(ctx, app.console.history.len(), 2);
    }

    // 4. Hide bottom tray while session is active
    let _ = app.update(AppMessage::BottomTray(BottomTrayAction::Close));
    jeeves_assert!(ctx, !app.show_bottom_tray);

    // Verify state and history survive
    jeeves_assert!(ctx, app.console.history.len() >= 2);

    // 5. Reopen bottom tray via View > Python Console
    let _ = app.update(AppMessage::OpenPythonConsole);
    jeeves_assert!(ctx, app.show_bottom_tray);
    jeeves_assert_eq!(ctx, app.active_bottom_tab, BottomTab::PythonConsole);

    // 6. Type and execute next command in the surviving session
    let _ = app.update(AppMessage::PythonConsole(tray_tab, PythonConsoleAction::InputChanged("x * 2".to_string())));
    let _ = app.update(AppMessage::PythonConsole(tray_tab, PythonConsoleAction::Submit));
    #[cfg(feature = "python")]
    {
        let result = ConsoleExecutionResult {
            output: "84\n".to_string(),
            is_error: false,
            needs_more_input: false,
        };
        let _ = app.update(AppMessage::PythonConsoleExecuted(tray_tab, result));
        let last = app.console.history.last().unwrap();
        jeeves_assert_eq!(ctx, last.input, "x * 2");
        jeeves_assert_eq!(ctx, last.output, "84\n");
    }
    #[cfg(not(feature = "python"))]
    {
        jeeves_assert_eq!(ctx, app.console.history.len(), 3);
        let last = app.console.history.last().unwrap();
        jeeves_assert_eq!(ctx, last.input, "x * 2");
    }

    // 7. Clear console via TabId(0)
    let _ = app.update(AppMessage::PythonConsole(tray_tab, PythonConsoleAction::Clear));
    jeeves_assert_eq!(ctx, app.console.history.len(), 0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, OutputStoreFifoEvictionAndJobCancellation, |ctx| {
    use crate::fascia::output::{DiagnosticSeverity, JobStatus, OutputStore};
    use std::sync::atomic::Ordering;

    let mut store = OutputStore::New();
    store.SetMaxEntries(3);

    // 1. Verify FIFO eviction preserves newest entries and discards oldest
    store.Log(DiagnosticSeverity::Info, "Test", "Entry 1");
    store.Log(DiagnosticSeverity::Warning, "Test", "Entry 2");
    store.Log(DiagnosticSeverity::Info, "Test", "Entry 3");
    jeeves_assert_eq!(ctx, store.Entries().Len(), 3);
    jeeves_assert_eq!(ctx, store.Entries()[0].message, "Entry 1");
    jeeves_assert_eq!(ctx, store.Entries()[2].message, "Entry 3");

    // Overflow by 2 entries
    store.Log(DiagnosticSeverity::Error, "Test", "Entry 4");
    store.Log(DiagnosticSeverity::Info, "Test", "Entry 5");
    jeeves_assert_eq!(ctx, store.Entries().Len(), 3);
    // Oldest entries ("Entry 1" and "Entry 2") are evicted; "Entry 3", "Entry 4", "Entry 5" retained
    jeeves_assert_eq!(ctx, store.Entries()[0].message, "Entry 3");
    jeeves_assert_eq!(ctx, store.Entries()[1].message, "Entry 4");
    jeeves_assert_eq!(ctx, store.Entries()[2].message, "Entry 5");

    // 2. Cancellation token handshake
    let job_id = store.StartJob("Cancellable Simulation", None);
    let token = store.JobCancellation(job_id).expect("Token must exist");
    jeeves_assert_eq!(ctx, token.load(Ordering::Acquire), false);
    jeeves_assert_eq!(ctx, store.ActiveJob().unwrap().id, job_id);

    // Cancel job
    store.CancelJob(job_id);
    jeeves_assert_eq!(ctx, token.load(Ordering::Acquire), true);
    jeeves_assert!(ctx, store.ActiveJob().is_none());
    jeeves_assert_eq!(ctx, store.GetJob(job_id).unwrap().status, JobStatus::Cancelled);

    // 3. Late/duplicate completion or failure cannot overwrite cancelled terminal status
    store.CompleteJob(job_id, "Late Success", Some("result://late".to_string()));
    jeeves_assert_eq!(ctx, store.GetJob(job_id).unwrap().status, JobStatus::Cancelled);
    store.FailJob(job_id, "Late Failure");
    jeeves_assert_eq!(ctx, store.GetJob(job_id).unwrap().status, JobStatus::Cancelled);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fascia, RubeSimulationTraceProvenanceAndStimulusVariability, |ctx| {
    use crate::fenst::rube_resource::{DADDA_STIMULUS, RunDadda};

    // Stimulus 1: default corner cases (0x0, 3x5, 7x9, 15x15)
    let trace1 = RunDadda(DADDA_STIMULUS.as_slice().into(), || false).unwrap();

    // Stimulus 2: different input pairs (1x1, 2x4, 6x8, 10x10)
    let stimulus2: [(u8, u8); 4] = [(1, 1), (2, 4), (6, 8), (10, 10)];
    let trace2 = RunDadda(stimulus2.as_slice().into(), || false).unwrap();

    // Verify two stimuli yield different traces
    jeeves_assert!(ctx, trace1 != trace2);
    jeeves_assert!(ctx, trace1.contains("Trellis Rube Engine"));
    jeeves_assert!(ctx, trace2.contains("Trellis Rube Engine"));
    jeeves_assert!(ctx, trace1.contains("$timescale 1ns $end"));
    jeeves_assert!(ctx, trace2.contains("$timescale 1ns $end"));
    jeeves_assert!(ctx, trace1.contains("$enddefinitions $end"));
    jeeves_assert!(ctx, trace2.contains("$enddefinitions $end"));
    jeeves_assert!(ctx, trace1.contains("$dumpvars"));
    jeeves_assert!(ctx, trace2.contains("$dumpvars"));
    jeeves_assert!(ctx, trace1.len() > 100);
    jeeves_assert!(ctx, trace2.len() > 100);

    // Verify provenance through app runner
    let mut app = AppState::new();
    let job_id = app.LaunchDaddaRecording(None, stimulus2.as_slice().into()).unwrap();
    DrainHeistJob(&mut app, job_id);

    let completed_job = app.output.GetJob(job_id).unwrap();
    jeeves_assert_eq!(ctx, completed_job.waveform.as_ref(), Some(&trace2));
    let expected_link = format!("waveform://job/{}", job_id.0);
    match &completed_job.status {
        crate::fascia::output::JobStatus::Completed { result_uri, .. } => {
            jeeves_assert_eq!(ctx, result_uri, &Some(expected_link.clone()));
        }
        _ => panic!("Expected completed job"),
    }

    // Opening link loads the exact originating run's trace
    let _ = app.update(AppMessage::OpenOutputLink(expected_link));
    let tab = app.tab_manager.active_tab().unwrap();
    let wf = app.Waveform(tab.id).unwrap();
    jeeves_assert!(ctx, wf.Model().SignalCount() >= 4);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, VectorAddRetainsItsComputeReview, |ctx| {
    use crate::fascia::examples_workspace::{DetailViewMode, ExamplesWorkspaceAction, WorkspaceScreen};
    use crate::fascia::output::JobStatus;
    use crate::fascia::ExplorerAction;
    use crate::swarm::ops::{StandardOpAccess, StandardOpCompletion, StandardOpElement};

    let     mut app = AppState::new();
    let     uri = "example://Swarm/SwarmVectorAddExample";
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(uri.into())));
    let     WorkspaceScreen::Detail(index) = app.examples_ws.screen else { panic!("Expected VectorAdd detail"); };
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(index)));
    let     runId = app.examples_ws.active_run_id.unwrap();
    let     jobId = app.examples_ws.runs[&runId].job_id;
    DrainHeistJob(&mut app, jobId);
    let     run = &app.examples_ws.runs[&runId];
    jeeves_assert_eq!(ctx, run.view_mode, DetailViewMode::OperationReview);
    let     result = run.OperationReview().expect("VectorAdd should retain its validated operation record");
    let     review = result.Review();
    jeeves_assert_eq!(ctx, review.ActiveItems(), 2);
    jeeves_assert_eq!(ctx, review.Invocations(), 64);
    jeeves_assert_eq!(ctx, review.Completion(), StandardOpCompletion::BackendSynchronization);
    jeeves_assert_eq!(ctx, review.Bindings().Size(), 3);
    review.Bindings().Traverse(|binding| {
        jeeves_assert_eq!(ctx, binding.element, StandardOpElement::F32);
        jeeves_assert_eq!(ctx, (binding.byte_offset, binding.byte_len, binding.element_count), (0, 8, 2));
    });
    jeeves_assert_eq!(ctx, review.Bindings()[0].access, StandardOpAccess::Read);
    jeeves_assert_eq!(ctx, review.Bindings()[1].access, StandardOpAccess::Read);
    jeeves_assert_eq!(ctx, review.Bindings()[2].access, StandardOpAccess::Write);
    jeeves_assert!(ctx, result.Summary().contains("[11.0, 22.0, -1.0, -1.0]"));
    let     reviewBefore = review.clone();
    let     JobStatus::Completed { result_uri: Some(link), .. } = &app.output.GetJob(jobId).unwrap().status else {
        panic!("VectorAdd should publish an Output link");
    };
    let     link = link.clone();
    let     jobCount = app.output.Jobs().Size();
    app.close_tab_internal(app.tab_manager.active_index().unwrap());
    let _ = app.update(AppMessage::OpenOutputLink(link));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(runId));
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&runId].OperationReview().unwrap().Review(), &reviewBefore);
    jeeves_assert_eq!(ctx, app.output.Jobs().Size(), jobCount);
    let _ = app.view();
});

jeeves_test!( Fascia, WaveformProbesBeyondVisibleSignals, |ctx| {
    use crate::fascia::waveform::{ WaveformAction, WaveformState };
    let     mut vcd = String::from( "$timescale 1ns $end\n$scope module chip $end\n");
    crate::silo::USeg::FromLen( 70).Traverse( |i| {
        vcd.push_str( &format!( "$var wire 1 n{i} wire{i} $end\n"));
    });
    vcd.push_str( "$upscope $end\n$enddefinitions $end\n#0\n0n69\n#10\n1n69\n");
    let     model = crate::fenst::waveform::ParseWaveform( "vcd", &vcd).unwrap();
    let     mut state = WaveformState::New( model.into());
    let     index = state.Model().FindSignal( "chip.wire69");
    state.Bind( index, "chip".into(), "wire69".into());
    state.Bind( index, "chip/child".into(), "alias69".into());
    jeeves_assert_eq!( ctx, state.Bindings().Size(), 1);
    jeeves_assert_eq!( ctx, state.Bindings()[0].Scope, "chip/child");
    jeeves_assert_eq!( ctx, state.Color( index), crate::fascia::signal_color::SignalColor( "alias69"));
    state.Update( WaveformAction::NextChange);
    jeeves_assert_eq!( ctx, state.CursorTime(), 10);
    jeeves_assert_eq!( ctx, state.Model().Signal( index).unwrap().ValueAt( state.CursorTime()), "1");
    state.Update( WaveformAction::ClearProbes);
    jeeves_assert_eq!( ctx, state.Bindings().Size(), 0);
    jeeves_assert_eq!( ctx, state.CursorTime(), 10);
    jeeves_assert_eq!( ctx, state.SelectedSignal(), u32::MAX);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, DaddaRecordingStaysWithItsExampleRun, |ctx| {
    use crate::fascia::examples_workspace::{DetailViewMode, ExamplesWorkspaceAction, WorkspaceScreen};
    use crate::fascia::output::{JobId, JobStatus, WAVEFORM_JOB_LINK_PREFIX};
    use crate::fascia::properties::InspectedTarget;
    use crate::fascia::{Cask2dAction, CommandId, ExplorerAction, PopupAction, WaveformAction};
    use crate::fenst::rube_resource::DADDA_EXAMPLE_URI;
    use crate::heist::scheduler::JobPriority;

    let     mut app = AppState::new();
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(DADDA_EXAMPLE_URI.into())));
    let     runId = app.examples_ws.active_run_id.unwrap();
    let     index = app.examples_ws.runs[&runId].catalog_index;
    let     runJob = app.examples_ws.runs[&runId].job_id;
    jeeves_assert_eq!(ctx, app.LaunchDaddaRecording(Some(runId), [(3, 5)].as_slice().into()), None);
    DrainHeistJob(&mut app, runJob);

    let     jobId = app.examples_ws.runs[&runId].PendingRecording().unwrap();
    jeeves_assert_eq!(ctx, app.LaunchDaddaRecording(Some(runId), [(3, 5)].as_slice().into()), None);
    DrainHeistJob(&mut app, jobId);
    let     job = app.output.GetJob(jobId).unwrap();
    let     JobStatus::Completed { result_uri: Some(link), .. } = &job.status else {
        panic!("Dadda recording should publish its Output link");
    };
    let     link = link.clone();
    let     recording = job.dadda.as_ref().unwrap().recording.as_ref().unwrap().clone();
    jeeves_assert_eq!(ctx, link, format!("{WAVEFORM_JOB_LINK_PREFIX}{}", jobId.0));
    let     samples: Vec<_> = recording.Samples().iter().map(|sample| (sample.a, sample.b, sample.product)).collect();
    jeeves_assert_eq!(ctx, samples, vec![(0, 0, 0), (3, 5, 15), (7, 9, 63), (15, 15, 225)]);
    let     view = recording.View();
    let     model = view.Model();
    for sample in recording.Samples() {
        for (port, value, bits) in [("a", sample.a, 4), ("b", sample.b, 4), ("p", sample.product, 8)] {
            for bit in 0..bits {
                let     name = format!("Dadda4x4.{port}{bit}");
                let     signal = model.Signal(model.FindSignal(&name)).unwrap();
                let     expected = if value & (1 << bit) == 0 { "0" } else { "1" };
                jeeves_assert_eq!(ctx, signal.ValueAt(sample.cycle), expected);
            }
        }
    }
    let     lastCycle = recording.Samples().last().unwrap().cycle;
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Waveform(runId, WaveformAction::SetCursorA(lastCycle))));
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&runId].waveform.as_ref().unwrap().CursorTime(), lastCycle);

    let     cycle = recording.Samples()[1].cycle;
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Waveform(runId, WaveformAction::SetCursorA(cycle))));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SwitchView(runId, DetailViewMode::Schematic)));
    let     schematic = app.examples_ws.runs[&runId].schematic.as_ref().unwrap().Viewer();
    let     layout = schematic.layout.as_ref().unwrap();
    let     pin = layout.Pins().iter().find(|pin| pin.ModuleName() == "Dadda4x4" && pin.PortName() == "p0").unwrap().clone();
    let     wire = layout.Wires().iter().find(|wire| wire.DriverModule() == "Dadda4x4" && wire.DriverPort() == "a2").unwrap();
    let     net = wire.NetName().to_string();
    let     child = wire.SinkModule().to_string();
    let     childPort = wire.SinkPort().to_string();
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, Cask2dAction::SelectPin(Some(pin)))));
    jeeves_assert!(ctx, matches!(app.properties.Target(), InspectedTarget::Custom { fields, .. }
        if fields.contains(&(format!("Cycle {cycle}"), "1".into()))));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, Cask2dAction::SelectPin(None))));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, Cask2dAction::SelectNet(Some(net.clone())))));
    jeeves_assert!(ctx, matches!(app.properties.Target(), InspectedTarget::Custom { fields, .. }
        if fields.contains(&(format!("Cycle {cycle}"), "0".into()))));
    let     waveform = app.examples_ws.runs[&runId].waveform.as_ref().unwrap();
    let     topCount = waveform.Bindings().Size();
    jeeves_assert!( ctx, topCount >= 2);
    let     signalIndex = waveform.SelectedSignal();
    jeeves_assert_eq!( ctx, waveform.Color( signalIndex), crate::fascia::signal_color::SignalColor( &net));
    let     internalNet = app.examples_ws.runs[&runId].schematic.as_ref().unwrap().Viewer().layout.as_ref().unwrap()
        .Wires().iter().find(|w| w.DriverModule() != "Dadda4x4" && w.SinkModule() != "Dadda4x4").unwrap().NetName().to_string();
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, Cask2dAction::SelectNet(Some(internalNet)))));
    jeeves_assert_eq!( ctx, app.examples_ws.runs[&runId].waveform.as_ref().unwrap().Bindings().Size(), topCount + 1);
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, Cask2dAction::SelectNet(Some(net.clone())))));
    if std::env::var_os( "TRELLIS_RENDER_RUBE").is_some()
    {
        use iced::advanced::renderer::{ Headless, Renderer };
        use iced::advanced::{ layout, widget::Tree };
        let     size = iced::Size::new( 1440.0, 1080.0);
        let     mut renderer = iced::futures::executor::block_on(
            iced::Renderer::new( iced::Font::DEFAULT, iced::Pixels( 14.0), Some( "tiny-skia"))).unwrap();
        [FasciaTheme::WindowsDark, FasciaTheme::WindowsLight].into_iter().for_each( |theme| {
            let     palette = theme.palette();
            app.examples_ws.SetSchematicPalette( runId, palette);
            let     mut view = crate::fascia::examples_workspace::ViewExamplesWorkspace( &app.examples_ws, palette, |a| a);
            let     mut tree = Tree::new( view.as_widget());
            let     node = view.as_widget_mut().layout( &mut tree, &renderer, &layout::Limits::new( iced::Size::ZERO, size));
            let     viewport = iced::Rectangle::with_size( size);
            renderer.reset( viewport);
            view.as_widget().draw( &tree, &mut renderer, &iced::Theme::Dark,
                &iced::advanced::renderer::Style { text_color: palette.text_primary },
                iced::advanced::Layout::new( &node), iced::mouse::Cursor::Unavailable, &viewport);
            let     mut pixels = renderer.screenshot( iced::Size::new( 1440, 1080), 1.0, palette.app_bg);
            pixels.chunks_exact_mut( 4).for_each( |p| p.swap( 0, 2));
            let     mut bmp = vec![0u8; 54];
            bmp[..2].copy_from_slice( b"BM");
            bmp[2..6].copy_from_slice( &(54 + pixels.len() as u32).to_le_bytes());
            bmp[10..14].copy_from_slice( &54u32.to_le_bytes());
            bmp[14..18].copy_from_slice( &40u32.to_le_bytes());
            bmp[18..22].copy_from_slice( &1440i32.to_le_bytes());
            bmp[22..26].copy_from_slice( &(-1080i32).to_le_bytes());
            bmp[26..28].copy_from_slice( &1u16.to_le_bytes());
            bmp[28..30].copy_from_slice( &32u16.to_le_bytes());
            bmp.extend( pixels);
            let     _ = std::fs::create_dir_all( "out");
            std::fs::write( format!( "out/rube-{}.bmp", if theme.is_dark() { "dark" } else { "light" }), bmp).unwrap();
        });
    }
    jeeves_assert_eq!( ctx, app.examples_ws.runs[&runId].schematic.as_ref().unwrap().Viewer().RecordedValue( &net), Some( "h0"));
    let _ = app.update( AppMessage::ExamplesWorkspace( ExamplesWorkspaceAction::Waveform( runId, WaveformAction::SetCursorA( lastCycle))));
    jeeves_assert_eq!( ctx, app.examples_ws.runs[&runId].schematic.as_ref().unwrap().Viewer().RecordedValue( &net), Some( "h1"));
    let _ = app.update( AppMessage::ExamplesWorkspace( ExamplesWorkspaceAction::Waveform( runId, WaveformAction::SelectSignal( signalIndex))));
    jeeves_assert_eq!( ctx, app.examples_ws.runs[&runId].schematic.as_ref().unwrap().Viewer().SelectedNet(), Some( net.as_str()));
    let _ = app.update( AppMessage::ExamplesWorkspace( ExamplesWorkspaceAction::Waveform( runId, WaveformAction::RemoveProbe( signalIndex))));
    jeeves_assert_eq!( ctx, app.examples_ws.runs[&runId].schematic.as_ref().unwrap().Viewer().RecordedValue( &net), None);
    let _ = app.update( AppMessage::ExamplesWorkspace( ExamplesWorkspaceAction::Schematic( runId, Cask2dAction::Pan( 1.0, 0.0))));
    jeeves_assert_eq!( ctx, app.examples_ws.runs[&runId].waveform.as_ref().unwrap().Bindings().Size(), topCount);
    let _ = app.update( AppMessage::ExamplesWorkspace( ExamplesWorkspaceAction::Waveform( runId, WaveformAction::SetCursorA( cycle))));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, Cask2dAction::PushHierarchy(child.clone()))));
    let     layout = app.examples_ws.runs[&runId].schematic.as_ref().unwrap().Viewer().layout.as_ref().unwrap();
    let     pin = layout.Pins().iter().find(|pin| pin.ModuleName() == child && pin.PortName() == childPort).unwrap().clone();
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, Cask2dAction::SelectPin(Some(pin)))));
    jeeves_assert!(ctx, matches!(app.properties.Target(), InspectedTarget::Custom { fields, .. }
        if fields.contains(&(format!("Cycle {cycle}"), "0".into()))));

    let     cancelled = app.LaunchDaddaRecording(Some(runId), [(1, 2)].as_slice().into()).unwrap();
    let     late = WaitForDaddaResult(&mut app, cancelled);
    let _ = app.update(AppMessage::CancelJob(cancelled));
    jeeves_assert!(ctx, matches!(app.output.GetJob(cancelled).unwrap().status, JobStatus::Cancelled));
    let     retry = app.LaunchDaddaRecording(Some(runId), [(2, 4)].as_slice().into()).unwrap();
    let _ = app.update(AppMessage::HeistEvent(late));
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&runId].PendingRecording(), Some(retry));
    DrainHeistJob(&mut app, retry);
    let     retryRecording = app.output.GetJob(retry).unwrap().dadda.as_ref().unwrap().recording.as_ref().unwrap();
    jeeves_assert_eq!(ctx, retryRecording.Samples()[0].product, 8);
    jeeves_assert!(ctx, app.output.GetJob(cancelled).unwrap().waveform.is_none());

    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::AdjustSplit(runId, 0.1)));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::ExtendSimulation(runId)));
    let     extendJob = app.examples_ws.runs[&runId].PendingRecording().unwrap();
    DrainHeistJob(&mut app, extendJob);
    let     extendedRec = app.output.GetJob(extendJob).unwrap().dadda.as_ref().unwrap().recording.as_ref().unwrap();
    jeeves_assert_eq!(ctx, extendedRec.Vectors().len(), 8);
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&runId].waveform.as_ref().unwrap().Bindings().Size(), topCount);

    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RestartSimulation(runId)));
    let     restartJob = app.examples_ws.runs[&runId].PendingRecording().unwrap();
    DrainHeistJob(&mut app, restartJob);
    let     restartedRec = app.output.GetJob(restartJob).unwrap().dadda.as_ref().unwrap().recording.as_ref().unwrap();
    jeeves_assert_eq!(ctx, restartedRec.Vectors().len(), 4);

    let     invalid = app.LaunchDaddaRecording(Some(runId), [(16, 4)].as_slice().into()).unwrap();
    DrainHeistJob(&mut app, invalid);
    jeeves_assert!(ctx, matches!(&app.output.GetJob(invalid).unwrap().status, JobStatus::Failed { error }
        if error.contains("exceeds four bits")));
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&runId].PendingRecording(), None);
    jeeves_assert!(ctx, app.examples_ws.runs[&runId].waveform.is_some());

    // Occupy every worker so Stop also exercises the scheduler's pre-start cancellation path.
    let     (entered, started) = std::sync::mpsc::channel();
    let     mut workers = Vec::new();
    for worker in 0..app.heist.WorkerCount() {
        let     (release, wait) = std::sync::mpsc::channel::<()>();
        let     entered = entered.clone();
        app.heist.Submit(JobId(u64::MAX - u64::from(worker)), JobPriority::High, "Test worker", move |_, _| {
            entered.send(()).unwrap();
            let _ = wait.recv();
        });
        workers.push(release);
    }
    for _ in 0..workers.len() {
        started.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    }
    let     queued = app.LaunchDaddaRecording(Some(runId), [(9, 2)].as_slice().into()).unwrap();
    let _ = app.ExecuteCommand(CommandId::RUN_STOP);
    drop(workers);
    jeeves_assert!(ctx, matches!(app.output.GetJob(queued).unwrap().status, JobStatus::Cancelled));
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&runId].PendingRecording(), None);

    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(index)));
    let     laterRun = app.examples_ws.active_run_id.unwrap();
    let     laterJob = app.examples_ws.runs[&laterRun].job_id;
    DrainHeistJob(&mut app, laterJob);
    let     laterSim = app.examples_ws.runs[&laterRun].PendingRecording().unwrap();
    DrainHeistJob(&mut app, laterSim);
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(laterRun));

    let     jobCount = app.output.Jobs().Len();
    app.close_tab_internal(app.tab_manager.active_index().unwrap());
    let _ = app.update(AppMessage::OpenOutputLink(link));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(runId));
    let     run = &app.examples_ws.runs[&runId];
    jeeves_assert_eq!(ctx, run.view_mode, DetailViewMode::Schematic);
    jeeves_assert!(ctx, std::ptr::eq(run.waveform.as_ref().unwrap().Model(), recording.View().Model()));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Waveform(runId, WaveformAction::SetCursorA(cycle))));
    app.close_tab_internal(app.tab_manager.active_index().unwrap());
    let _ = app.ExecuteCommand(CommandId::VIEW_QUICK_OPEN);
    let _ = app.update(AppMessage::Popup(PopupAction::QueryChanged(format!("recording {} ·", jobId.0))));
    let _ = app.update(AppMessage::Popup(PopupAction::SubmitSelection));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(runId));
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&runId].waveform.as_ref().unwrap().CursorTime(), cycle);
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), jobCount);
    let _ = app.view();
});

jeeves_test!(Fascia, AllRubeExamplesSimulateAtOutset, |ctx| {
    use crate::fascia::examples_workspace::DetailViewMode;
    use crate::fenst::rube_resource::{ADDER8_EXAMPLE_URI, FULL_ADDER_EXAMPLE_URI, KARST_SYSTEM_EXAMPLE_URI};

    for uri in [FULL_ADDER_EXAMPLE_URI, ADDER8_EXAMPLE_URI, KARST_SYSTEM_EXAMPLE_URI] {
        let     mut app = AppState::new();
        let _ = app.update(AppMessage::RunExample(uri.into()));
        let     runId = app.examples_ws.active_run_id.unwrap();
        let     runJob = app.examples_ws.runs[&runId].job_id;
        DrainHeistJob(&mut app, runJob);
        let     simJob = app.examples_ws.runs[&runId].PendingRecording().expect("Rube example should simulate at outset");
        DrainHeistJob(&mut app, simJob);
        let     rec = &app.examples_ws.runs[&runId];
        jeeves_assert_eq!(ctx, rec.view_mode, DetailViewMode::Schematic);
        let     wf = rec.waveform.as_ref().expect("Waveform should be populated");
        jeeves_assert!(ctx, !wf.Bindings().IsEmpty());
    }
});

jeeves_test!( Fascia, ContextualCommandEnablementSaveAndRun, |ctx| {
    use crate::fascia::command::{CommandId, CommandRegistry};
    use crate::fascia::tabs::TabKind;

    let mut app = AppState::new();

    // 1. Initial clean file cannot be saved
    jeeves_assert_eq!(ctx, app.CommandContext().can_save, false);
    jeeves_assert_eq!(ctx, CommandRegistry::IsAvailable(CommandId::FILE_SAVE, &app.CommandContext()), false);

    // 2. Open read-only VCD waveform: cannot be saved
    let vcd_content = "$timescale 1ns $end\n$scope module test $end\n$var wire 1 ! clk $end\n$upscope $end\n$enddefinitions $end\n$dumpvars\n0!\n$end\n";
    let wf = crate::fenst::ParseWaveform("vcd", vcd_content).unwrap();
    app.OpenWaveformDocument("Test Waveform".to_string(), crate::fascia::WaveformState::New(wf.into()));
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::VcdViewer);
    jeeves_assert_eq!(ctx, app.CommandContext().can_save, false);
    jeeves_assert_eq!(ctx, CommandRegistry::IsAvailable(CommandId::FILE_SAVE, &app.CommandContext()), false);

    // 3. Run is disabled when there is no runnable example target
    jeeves_assert_eq!(ctx, app.CommandContext().has_runnable_example, false);
    jeeves_assert_eq!(ctx, CommandRegistry::IsAvailable(CommandId::RUN_EXAMPLE, &app.CommandContext()), false);

    // Select valid runnable example in explorer: Run becomes enabled
    app.explorer.selected_path = Some(PathBuf::from("example://Rube/DaddaMultiplier4x4"));
    jeeves_assert_eq!(ctx, app.CommandContext().has_runnable_example, true);
    jeeves_assert_eq!(ctx, CommandRegistry::IsAvailable(CommandId::RUN_EXAMPLE, &app.CommandContext()), true);

    // 4. Stop is disabled when no job is active
    jeeves_assert_eq!(ctx, app.CommandContext().has_active_job, false);
    jeeves_assert_eq!(ctx, CommandRegistry::IsAvailable(CommandId::RUN_STOP, &app.CommandContext()), false);

    // Start simulation job: Stop becomes enabled
    let _ = app.LaunchDaddaRecording(None, crate::fenst::rube_resource::DADDA_STIMULUS.as_slice().into());
    jeeves_assert_eq!(ctx, app.CommandContext().has_active_job, true);
    jeeves_assert_eq!(ctx, CommandRegistry::IsAvailable(CommandId::RUN_STOP, &app.CommandContext()), true);

    // Stop job via CommandId::RUN_STOP
    let _ = app.ExecuteCommand(CommandId::RUN_STOP);
    jeeves_assert_eq!(ctx, app.CommandContext().has_active_job, false);
    jeeves_assert_eq!(ctx, CommandRegistry::IsAvailable(CommandId::RUN_STOP, &app.CommandContext()), false);
});

// Wait for dadda result
fn WaitForDaddaResult(app: &mut AppState, jobId: crate::fascia::output::JobId) -> crate::fascia::HeistUiEvent
{
    use crate::fascia::HeistUiEvent;
    let     deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if let Some(event) = app.heist.PollTestEvent() {
            if matches!(event, HeistUiEvent::DaddaRecorded { job_id, .. } if job_id == jobId) {
                return event;
            }
            let _ = app.update(AppMessage::HeistEvent(event));
        } else {
            assert!(std::time::Instant::now() < deadline, "Dadda worker did not publish a recording");
            std::thread::yield_now();
        }
    }
}

// Drain heist job
fn DrainHeistJob(app: &mut crate::fascia::AppState, jobId: crate::fascia::output::JobId)
{
    use crate::fascia::{AppMessage, heist_bridge::HeistUiEvent};
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop
    {
        if let Some(event) = app.heist.PollTestEvent() {
            let finished = matches!(event, HeistUiEvent::Finished { job_id } if job_id == jobId);
            let _ = app.update(AppMessage::HeistEvent(event));
            if finished {
                return;
            }
        } else {
            assert!(std::time::Instant::now() < deadline, "Heist worker did not finish");
            std::thread::yield_now();
        }
    }
}

jeeves_test!( Fascia, MathPlotPublicationAndStop, |ctx| {
    use crate::fascia::{CommandId, HeistUiEvent, output::JobStatus};
    use crate::fenst::fresco_resource::OpenFrescoExample;

    let mut app = AppState::new();
    let doc = OpenFrescoExample("example://Fresco/Plot3dSurface").unwrap();
    let source = app.OpenFrescoDocument(doc);
    let sourceIndex = app.tab_manager.active_index().unwrap();
    let tabCount = app.tab_manager.tabs().Len();

    // Hold a real worker result until after Stop, then deliver it to the UI.
    let _ = app.ExecuteCommand(CommandId::MATH_PLOT_2D);
    let job = app.output.StoppableJob().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let queued = loop {
        assert!(std::time::Instant::now() < deadline, "Plot worker did not produce a result");
        match app.heist.PollTestEvent() {
            Some(event @ HeistUiEvent::FrescoPlot2dCompleted { result: Ok(_), .. }) => break event,
            Some(event) => { let _ = app.update(AppMessage::HeistEvent(event)); }
            None => std::thread::yield_now(),
        }
    };
    jeeves_assert!(ctx, app.CommandContext().has_active_job);
    let _ = app.ExecuteCommand(CommandId::RUN_STOP);
    let _ = app.update(AppMessage::HeistEvent(queued.clone()));
    DrainHeistJob(&mut app, job);
    jeeves_assert_eq!(ctx, app.output.GetJob(job).unwrap().status, JobStatus::Cancelled);
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount);

    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let eval = app.Fresco(source).unwrap().ActiveEvalJobId().unwrap();
    let _ = app.ExecuteCommand(CommandId::RUN_STOP);
    jeeves_assert!(ctx, !app.Fresco(source).unwrap().IsEvaluating());
    jeeves_assert_eq!(ctx, app.output.GetJob(eval).unwrap().status, JobStatus::Cancelled);

    // A superseded result and a result overtaken by an input change can arrive late.
    let _ = app.ExecuteCommand(CommandId::MATH_PLOT_2D);
    let old = app.output.StoppableJob().unwrap();
    let _ = app.ExecuteCommand(CommandId::MATH_PLOT_2D);
    let newer = app.output.StoppableJob().unwrap();
    jeeves_assert_eq!(ctx, app.output.GetJob(old).unwrap().status, JobStatus::Cancelled);
    let _ = app.update(AppMessage::Fresco(source, crate::fascia::math_view::FrescoAction::SetVarBinding("x".into(), 3.0)));
    jeeves_assert_eq!(ctx, app.output.GetJob(newer).unwrap().status, JobStatus::Cancelled);
    let mut late = queued.clone();
    if let HeistUiEvent::FrescoPlot2dCompleted { job_id, .. } = &mut late {
        *job_id = newer;
    }
    let _ = app.update(AppMessage::HeistEvent(late));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount);

    let _ = app.ExecuteCommand(CommandId::MATH_PLOT_2D);
    let plot = app.output.StoppableJob().unwrap();
    DrainHeistJob(&mut app, plot);
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::Plot2d);
    jeeves_assert!(ctx, matches!(app.output.GetJob(plot).unwrap().status, JobStatus::Completed { .. }));
    let mut duplicate = queued;
    if let HeistUiEvent::FrescoPlot2dCompleted { job_id, .. } = &mut duplicate {
        *job_id = plot;
    }
    let _ = app.update(AppMessage::HeistEvent(duplicate));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount + 1);

    app.tab_manager.select_tab(sourceIndex);
    let _ = app.ExecuteCommand(CommandId::MATH_PLOT_3D);
    let surface = app.output.StoppableJob().unwrap();
    DrainHeistJob(&mut app, surface);
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::ObjViewer);
    jeeves_assert!(ctx, matches!(app.output.GetJob(surface).unwrap().status, JobStatus::Completed { .. }));

    app.tab_manager.select_tab(sourceIndex);
    let _ = app.ExecuteCommand(CommandId::MATH_PLOT_3D);
    let missing = app.output.StoppableJob().unwrap();
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::Finished { job_id: missing }));
    DrainHeistJob(&mut app, missing);
    jeeves_assert!(ctx, matches!(app.output.GetJob(missing).unwrap().status, JobStatus::Failed { .. }));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount + 2);

    let _ = app.ExecuteCommand(CommandId::MATH_PLOT_3D);
    let closed = app.output.StoppableJob().unwrap();
    let _ = app.update(AppMessage::CloseTab(sourceIndex));
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::FrescoPlot3dCompleted {
        job_id: closed, title: "Closed surface".into(), result: Err("Late error".into()),
    }));
    jeeves_assert_eq!(ctx, app.output.GetJob(closed).unwrap().status, JobStatus::Cancelled);
    jeeves_assert!(ctx, !app.CommandContext().has_active_job);
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount + 1);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, BuiltinPlotLinksPublishThroughHeist, |ctx| {
    use crate::fascia::{CommandId, HeistUiEvent, output::JobStatus};
    use crate::fenst::fresco_document::FrescoDocument;

    let mut app = AppState::new();
    app.OpenFrescoDocument(FrescoDocument::CreateExample());
    let sourceIndex = app.tab_manager.active_index().unwrap();
    let tabCount    = app.tab_manager.tabs().Len();
    let curvesPath  = PathBuf::from("example://Fresco/Plot2dCurves");
    let surfacePath = PathBuf::from("example://Fresco/Plot3dSurface");

    let _ = app.update(AppMessage::OpenFile(curvesPath.clone()));
    let first = app.output.StoppableJob().unwrap();
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let late = loop
    {
        assert!(std::time::Instant::now() < deadline, "Built-in plot worker did not report success");
        match app.heist.PollTestEvent() {
            Some(event @ HeistUiEvent::FrescoPlot2dCompleted { job_id, result: Ok(_), .. })
                if job_id == first => break event,
            Some(event) => { let _ = app.update(AppMessage::HeistEvent(event)); }
            None => std::thread::yield_now(),
        }
    };
    let _ = app.update(AppMessage::OpenFile(curvesPath));
    let second = app.output.StoppableJob().unwrap();
    jeeves_assert_eq!(ctx, app.output.GetJob(first).unwrap().status, JobStatus::Cancelled);
    let _ = app.update(AppMessage::HeistEvent(late));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount);
    app.close_tab_internal(sourceIndex);
    jeeves_assert_eq!(ctx, app.output.StoppableJob(), Some(second));
    DrainHeistJob(&mut app, second);
    let plot = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, plot.kind, TabKind::Plot2d);
    jeeves_assert_eq!(ctx, &plot.title, "2D Plot: Plot2dCurves");
    jeeves_assert!(ctx, matches!(app.output.GetJob(second).unwrap().status, JobStatus::Completed { .. }));

    let _ = app.update(AppMessage::OpenFile(surfacePath.clone()));
    let stopped = app.output.StoppableJob().unwrap();
    let _ = app.ExecuteCommand(CommandId::RUN_STOP);
    jeeves_assert_eq!(ctx, app.output.GetJob(stopped).unwrap().status, JobStatus::Cancelled);
    let _ = app.update(AppMessage::OpenFile(surfacePath));
    let surface = app.output.StoppableJob().unwrap();
    DrainHeistJob(&mut app, surface);
    let geometry = app.tab_manager.active_tab().unwrap();
    jeeves_assert_eq!(ctx, geometry.kind, TabKind::ObjViewer);
    jeeves_assert_eq!(ctx, &geometry.title, "3D Surface: Plot3dSurface");
    jeeves_assert!(ctx, app.Geometry(geometry.id).is_some());
    jeeves_assert!(ctx, matches!(app.output.GetJob(surface).unwrap().status, JobStatus::Completed { .. }));
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount + 1);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FrescoViewerEditEvalExportAndKeyboardNavigation, |ctx| {
    use crate::fascia::app::AppState;
    use crate::fascia::command::CommandId;
    use crate::fascia::math_view::{FrescoAction, MathFocusTarget};
    use crate::fenst::{FrescoDocument, FrescoRoot};
    use crate::fresco::ExprRepos;
    use crate::silo::Stash;

    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".to_string(), true);
    let one = repos.RealCreate(1.0);
    let expr = repos.AddCreate(x, one);
    let mut roots = Stash::WithCapacity(1);
    roots.Push(FrescoRoot::Scalar("f", expr));
    let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    let origId = doc.Id();

    let mut app = AppState::new();
    let tabId = app.OpenFrescoDocument(doc);
    let viewer = app.FrescoMut(tabId).unwrap();
    jeeves_assert_eq!(ctx, viewer.FocusTarget(), MathFocusTarget::Canvas);

    // 1. Keyboard term navigation cycles occurrences cleanly
    viewer.Update(FrescoAction::NextOccurrence);
    let firstOcc = viewer.SelectedOccurrenceId();
    jeeves_assert!(ctx, firstOcc != u32::MAX);
    viewer.Update(FrescoAction::NextOccurrence);
    jeeves_assert!(ctx, viewer.SelectedOccurrenceId() != firstOcc);
    viewer.Update(FrescoAction::PrevOccurrence);
    jeeves_assert_eq!(ctx, viewer.SelectedOccurrenceId(), firstOcc);

    // 2. Variable binding and bounded evaluation
    viewer.Update(FrescoAction::SetVarBinding("x".to_string(), 4.0));
    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let jobId = app.Fresco(tabId).unwrap().ActiveEvalJobId().unwrap();
    DrainHeistJob(&mut app, jobId);
    jeeves_assert!(ctx, matches!(app.output.GetJob(jobId).unwrap().status,
                                crate::fascia::output::JobStatus::Completed { .. }));
    let viewer = app.FrescoMut(tabId).unwrap();
    jeeves_assert_eq!(ctx, viewer.LastEvalResult(), Some(&Ok(5.0)));
    jeeves_assert!(ctx, viewer.LastEvalCounters().is_some());

    // Cancellation flag updates focus cleanly
    viewer.Update(FrescoAction::CancelEvaluation);
    jeeves_assert_eq!(ctx, viewer.FocusTarget(), MathFocusTarget::Canvas);

    // 3. Isolated scalar edit mode: failed candidate leaves doc/revision/roots/lookup/result intact
    viewer.Update(FrescoAction::ToggleEditMode);
    jeeves_assert!(ctx, viewer.IsEditMode());
    jeeves_assert_eq!(ctx, viewer.FocusTarget(), MathFocusTarget::EditInput);
    viewer.Update(FrescoAction::SetEditBuffer("x + * 2".to_string()));
    viewer.Update(FrescoAction::CommitScalarEdit);
    jeeves_assert!(ctx, viewer.IsEditMode());
    jeeves_assert!(ctx, viewer.EditError().is_some());
    jeeves_assert_eq!(ctx, viewer.Document().Id(), origId);
    jeeves_assert_eq!(ctx, viewer.Document().Revision(), 1);
    jeeves_assert_eq!(ctx, viewer.LastEvalResult(), Some(&Ok(5.0)));

    // Valid scalar replacement increments revision, restores Canvas focus, and evaluates new formula
    viewer.Update(FrescoAction::SetEditBuffer("x^2 + 3".to_string()));
    viewer.Update(FrescoAction::CommitScalarEdit);
    jeeves_assert!(ctx, !viewer.IsEditMode());
    jeeves_assert!(ctx, viewer.EditError().is_none());
    jeeves_assert_eq!(ctx, viewer.FocusTarget(), MathFocusTarget::Canvas);
    jeeves_assert_eq!(ctx, viewer.Document().Id(), origId);
    jeeves_assert_eq!(ctx, viewer.Document().Revision(), 2);

    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let jobId = app.Fresco(tabId).unwrap().ActiveEvalJobId().unwrap();
    DrainHeistJob(&mut app, jobId);
    jeeves_assert_eq!(ctx, app.Fresco(tabId).unwrap().LastEvalResult(), Some(&Ok(19.0)));

    // 4. Shared command registry export (display-text & SVG)
    let _ = app.ExecuteCommand(CommandId::MATH_EXPORT_TEXT);
    let _ = app.ExecuteCommand(CommandId::MATH_EXPORT_SVG);
    let viewer = app.Fresco(tabId).unwrap();
    jeeves_assert!(ctx, viewer.LastExportText().is_some_and(|r| r.is_ok()));
    jeeves_assert!(ctx, viewer.LastExportSvg().is_some_and(|r| r.as_ref().is_ok_and(|s| s.contains("<svg"))));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ExamplesWorkspaceCatalogAndRunStateMachine, |ctx| {
    use crate::fascia::command::CommandId;
    use crate::fascia::examples::ExampleCompletion;
    use crate::fascia::examples_workspace::{
        DetailViewMode, ExampleRunStatus, ExamplesWorkspaceAction, ExamplesWorkspaceState,
        WorkspaceScreen,
    };
    use crate::fascia::output::JobId;
    use crate::fascia::{AppMessage, AppState};
    use crate::fenst::example::XplrExample;
    use crate::fenst::fresco_resource::FRESCO_EXAMPLE_URI;

    let mut app = AppState::new();
    let palette = app.palette();

    // 1. Command focuses ActivityTab::Examples & ExplorerTab::Examples without opening a content tab
    let tabs_before = app.tab_manager.tabs().Len();
    let _ = app.ExecuteCommand(CommandId::VIEW_OPEN_EXAMPLES);
    jeeves_assert_eq!(
        ctx,
        app.active_activity_tab,
        Some(crate::fascia::ActivityTab::Examples)
    );
    jeeves_assert!(ctx, app.show_sidebar);
    jeeves_assert_eq!(ctx, app.explorer.active_tab, ExplorerTab::Examples);
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabs_before);

    // 2. Catalog matches XplrExample::Registered() 1:1 and excludes synthetic FRESCO_EXAMPLE_URI
    let reg = XplrExample::Registered();
    let catalog = app.examples_ws.Catalog();
    jeeves_assert_eq!(ctx, catalog.len(), reg.Len() as usize);
    let suites = [
        "Crew", "Fascia", "Fenst", "Fleck", "Flock", "Flux", "Fresco",
        "Heist", "Karst", "Labyrinth", "Rube", "Shard", "Silo", "Swarm", "Symph", "Zephyr",
        #[cfg( feature = "python")]
        "Python",
    ];
    suites.iter().for_each( |suite| {
        assert!(catalog.iter().any( |item| item.suite == *suite), "Empty example suite: {suite}");
    });
    jeeves_assert!(ctx, catalog.iter().all( |item| item.summary != item.uri));
    jeeves_assert!(
        ctx,
        !app.examples_ws.Catalog().iter().any(|c| c.uri == FRESCO_EXAMPLE_URI)
    );

    // 3. AllocateRun guards concurrent runs & CompleteRun rejects stale/duplicate completions
    let mut ws = ExamplesWorkspaceState::New();
    if let Some((run_id, ex)) = ws.AllocateRun(0, JobId(1)) {
        jeeves_assert!(ctx, ws.IsBusy());
        jeeves_assert!(ctx, ws.AllocateRun(0, JobId(2)).is_none());

        let result = ex.Run();
        let completion = ExampleCompletion::New(result);
        ws.CompleteRun(run_id + 99, completion.clone(), &palette);
        jeeves_assert!(ctx, ws.IsBusy());

        ws.CompleteRun(run_id, completion.clone(), &palette);
        jeeves_assert!(ctx, !ws.IsBusy());
        let rec = ws.runs.get(&run_id).expect("Completed run record");
        jeeves_assert_eq!(ctx, rec.status, ExampleRunStatus::Passed);

        // Duplicate completion is ignored
        ws.CompleteRun(run_id, completion, &palette);
    }

    let waveformUri = "example://Fascia/VcdWaveformViewer";
    let waveformIndex = catalog.iter().position( |item| item.uri == waveformUri).unwrap();
    let (runId, example) = ws.AllocateRun(waveformIndex, JobId(2)).unwrap();
    ws.CompleteRun(runId, ExampleCompletion::New(example.Run()), &palette);
    let run = &ws.runs[&runId];
    jeeves_assert_eq!(ctx, run.view_mode, DetailViewMode::Waveform);
    jeeves_assert_eq!(ctx, run.waveform.as_ref().unwrap().CursorTime(), 0);

    // 4. Navigation between Gallery and Detail preserves search & filter state
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SearchChanged("dadda".into())));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SelectSuite(Some("Rube".into()))));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::OpenDetail(0)));
    jeeves_assert!(ctx, matches!(app.examples_ws.screen, WorkspaceScreen::Detail(0)));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::BackToGallery));
    jeeves_assert!(ctx, matches!(app.examples_ws.screen, WorkspaceScreen::Gallery));
    jeeves_assert_eq!(ctx, app.examples_ws.search_query, "dadda");
    jeeves_assert_eq!(ctx, app.examples_ws.suite_filter.as_deref(), Some("Rube"));

    let _ = DetailViewMode::ResultTree;
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ExampleOutputReopensTheOriginalRun, |ctx| {
    use crate::fascia::examples::ExampleCompletion;
    use crate::fascia::examples_workspace::{DetailViewMode, ExampleRunStatus, ExamplesWorkspaceAction, WorkspaceScreen};
    use crate::fascia::output::JobStatus;
    use crate::fascia::HeistUiEvent;

    let mut app = AppState::new();
    let uri = crate::fenst::fresco_resource::FRESCO_PLOTTING_URI;
    let index = app.examples_ws.Catalog().iter().position(|item| item.uri == uri).unwrap();
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(PathBuf::from(uri))));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Detail(index));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 0);
    let tabCount = app.tab_manager.tabs().Len();

    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(index)));
    let firstRun = app.examples_ws.active_run_id.unwrap();
    let firstJob = app.examples_ws.runs[&firstRun].job_id;
    DrainHeistJob(&mut app, firstJob);
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SwitchView(firstRun, DetailViewMode::Plot2d)));
    let plotJob = app.output.StoppableJob().unwrap();
    DrainHeistJob(&mut app, plotJob);
    let original = &app.examples_ws.runs[&firstRun];
    jeeves_assert_eq!(ctx, original.view_mode, DetailViewMode::Plot2d);
    jeeves_assert!(ctx, original.plot_2d.is_some());
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SwitchView(firstRun, DetailViewMode::Plot3d)));
    let surfaceJob = app.output.StoppableJob().unwrap();
    DrainHeistJob(&mut app, surfaceJob);
    let original = &app.examples_ws.runs[&firstRun];
    jeeves_assert!(ctx, original.plot_3d.as_ref().and_then(|view| view.Asset()).is_some());
    jeeves_assert_eq!(ctx, app.tab_manager.tabs().Len(), tabCount);
    let JobStatus::Completed { result_uri: Some(link), .. } = &app.output.GetJob(firstJob).unwrap().status else {
        panic!("The successful example must have a result link");
    };
    let link = link.clone();

    let failedJob = app.output.StartJob("Failing example", None);
    let (failedRun, _) = app.examples_ws.AllocateRun(index, failedJob).unwrap();
    let rejected = ExampleCompletion::New(Err("Failed example run".into()));
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::ExampleCompleted {
        run_id: failedRun, job_id: firstJob, completion: rejected.clone(),
    }));
    jeeves_assert!(ctx, app.examples_ws.IsBusy());
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::ExampleCompleted {
        run_id: failedRun, job_id: failedJob, completion: rejected,
    }));
    let latest = app.examples_ws.LatestRunFor(index).unwrap();
    jeeves_assert_eq!(ctx, latest.run_id, failedRun);
    jeeves_assert!(ctx, matches!(latest.status, ExampleRunStatus::Failed(_)));

    let fleckUri = "example://Fleck/ExtrudeAndCsg3d";
    let fleckIndex = app.examples_ws.Catalog().iter().position(|item| item.uri == fleckUri).unwrap();
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(PathBuf::from(fleckUri))));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(fleckIndex)));
    let fleckRun = app.examples_ws.active_run_id.unwrap();
    let fleckJob = app.examples_ws.runs[&fleckRun].job_id;
    DrainHeistJob(&mut app, fleckJob);
    let geometry = &app.examples_ws.runs[&fleckRun];
    jeeves_assert_eq!(ctx, geometry.view_mode, DetailViewMode::Plot3d);
    jeeves_assert!(ctx, geometry.plot_3d.as_ref().and_then(|view| view.Asset()).is_some());

    let jobCount = app.output.Jobs().Len();
    let tabIndex = app.tab_manager.active_index().unwrap();
    app.close_tab_internal(tabIndex);
    let _ = app.update(AppMessage::OpenOutputLink(link));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(firstRun));
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::ExamplesWorkspace);
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), jobCount);
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&firstRun].status, ExampleRunStatus::Passed);

    let circuit = PathBuf::from("example://Rube/Adder8Example");
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(circuit)));
    jeeves_assert_eq!(ctx, app.tab_manager.active_tab().unwrap().kind, TabKind::ExamplesWorkspace);
    jeeves_assert!(ctx, app.examples_ws.active_run_id.is_some());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FullAdderSchematicStaysWithItsExampleRun, |ctx| {
    use crate::fascia::examples::ExampleCompletion;
    use crate::fascia::examples_workspace::{
        DetailViewMode, ExamplesWorkspaceAction, FULL_ADDER_EXAMPLE_URI, WorkspaceScreen,
    };
    use crate::fascia::output::JobStatus;
    use crate::fascia::properties::InspectedTarget;
    use crate::fascia::{Cask2dAction, CommandId, FasciaTheme, HeistUiEvent, PopupAction};
    use crate::rube::{FullAdder, Layout};

    let     mut app = AppState::new();
    let     path    = PathBuf::from(FULL_ADDER_EXAMPLE_URI);
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(path)));
    let     run = app.examples_ws.active_run_id.unwrap();
    let     index = app.examples_ws.runs[&run].catalog_index;
    let     job = app.examples_ws.runs[&run].job_id;
    let _ = app.update(AppMessage::Popup(PopupAction::CloseModal));
    let _ = app.ExecuteCommand(CommandId::VIEW_QUICK_OPEN);
    let _ = app.update(AppMessage::Popup(PopupAction::QueryChanged("full adder".into())));
    let _ = app.update(AppMessage::Popup(PopupAction::SubmitSelection));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(run));
    DrainHeistJob(&mut app, job);
    let     simJob = app.examples_ws.runs[&run].PendingRecording().unwrap();
    DrainHeistJob(&mut app, simJob);
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 2);
    let     JobStatus::Completed { result_uri: Some(link), .. } = &app.output.GetJob(job).unwrap().status else {
        panic!("Full Adder should have a link to its run");
    };
    let     link = link.clone();

    let     view = app.examples_ws.runs[&run].schematic.as_ref().unwrap().Viewer();
    let     layout = view.layout.as_ref().unwrap();
    jeeves_assert!(ctx, layout.FindNodeByName("HA1").is_some());
    let     halfAdderIndex = layout.Nodes().iter().position(|node| node.Name() == "HA1").unwrap();
    jeeves_assert!(ctx, layout.Pins().iter().any(|pin| pin.PortName() == "sum"));
    let     pin = layout.Pins().iter().find(|pin| pin.PortName() == "a" && !pin.NetName().is_empty()).unwrap().clone();
    let     net = pin.NetName().to_string();
    let     schematic = |runId, action| AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, action));
    let _ = app.update(schematic(run, Cask2dAction::Hover(Some(pin.clone()), None)));
    jeeves_assert_eq!(ctx, app.examples_ws.runs[&run].schematic.as_ref().unwrap().Viewer().HoveredNet(), Some(net.as_str()));
    let _ = app.update(schematic(run, Cask2dAction::SelectPin(Some(pin))));
    jeeves_assert!(ctx, matches!(app.properties.Target(), InspectedTarget::Custom { title, fields, .. }
        if title == "Circuit Pin" && fields.iter().any(|(field, value)| field == "Net" && value == &net)));

    let _ = app.update(AppMessage::ExampleSchematicKey(Cask2dAction::SelectAdjacentPin(1)));
    jeeves_assert!(ctx, app.examples_ws.runs[&run].schematic.as_ref().unwrap().Viewer().SelectedPin().is_some());
    let _ = app.update(AppMessage::ExampleSchematicKey(Cask2dAction::SelectAdjacentNode(1)));
    let _ = app.update(AppMessage::ExampleSchematicKey(Cask2dAction::SelectAdjacentNode(halfAdderIndex as i32)));
    let _ = app.update(AppMessage::ExampleSchematicKey(Cask2dAction::InspectSelection));
    let _ = app.update(schematic(run, Cask2dAction::PushHierarchy("missing".into())));
    let     view = app.examples_ws.runs[&run].schematic.as_ref().unwrap().Viewer();
    jeeves_assert!(ctx, view.uri.ends_with("/HA1"));
    jeeves_assert!(ctx, view.layout.as_ref().unwrap().FindNodeByName("Xor").is_some());
    jeeves_assert_eq!(ctx, view.history.len(), 1);
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SwitchView(run, DetailViewMode::ResultTree)));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SwitchView(run, DetailViewMode::Schematic)));

    // A different result at the same catalog URI exposes any accidental provider lookup.
    let     laterJob = app.output.StartJob("Alternate circuit", None);
    let     (laterRun, _) = app.examples_ws.AllocateRun(index, laterJob).unwrap();
    let     mut alternate = Layout::New();
    let     adder = FullAdder::New(&mut alternate, "RetainedOnly");
    let     alternate = alternate.IntoCircuitWithPath(adder.Id(), FULL_ADDER_EXAMPLE_URI);
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::ExampleCompleted {
        job_id: laterJob,
        run_id: laterRun,
        completion: ExampleCompletion::New(Ok(Box::new(alternate))),
    }));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SelectRun(laterRun)));
    let _ = app.update(schematic(laterRun, Cask2dAction::PushHierarchy("HA1".into())));
    let _ = app.update(schematic(laterRun, Cask2dAction::NavigateBreadcrumb(1)));
    let _ = app.update(schematic(laterRun, Cask2dAction::Refresh));
    let     view = app.examples_ws.runs[&laterRun].schematic.as_ref().unwrap().Viewer();
    jeeves_assert_eq!(ctx, view.layout.as_ref().unwrap().Nodes()[0].Name(), "RetainedOnly");

    let     active = app.tab_manager.active_index().unwrap();
    app.close_tab_internal(active);
    let _ = app.update(AppMessage::OpenOutputLink(link));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(run));
    jeeves_assert!(ctx, app.examples_ws.runs[&run].schematic.as_ref().unwrap().Viewer().uri.ends_with("/HA1"));
    jeeves_assert!(ctx, matches!(app.properties.Target(), InspectedTarget::Custom { title, breadcrumb, .. }
        if title == "Circuit Module" && breadcrumb == &format!("Run {run} · {FULL_ADDER_EXAMPLE_URI}/HA1")));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 4);
    let _ = app.ExecuteCommand(CommandId::VIEW_QUICK_OPEN);
    let _ = app.update(AppMessage::Popup(PopupAction::QueryChanged(format!("run {laterRun}"))));
    let _ = app.update(AppMessage::Popup(PopupAction::SubmitSelection));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(laterRun));
    let _ = app.update(AppMessage::SelectTheme(FasciaTheme::WindowsLight));
    let     view = app.examples_ws.runs[&laterRun].schematic.as_ref().unwrap().Viewer();
    jeeves_assert_eq!(ctx, view.palette, Some(app.palette()));
    jeeves_assert_eq!(ctx, view.layout.as_ref().unwrap().Nodes()[0].Name(), "RetainedOnly");
    let _ = app.update(AppMessage::ExampleSchematicKey(Cask2dAction::PopHierarchy));
    jeeves_assert!(ctx, app.examples_ws.runs[&laterRun].schematic.as_ref().unwrap().Viewer().uri.ends_with("/HA1"));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 4);
    let _ = app.view();
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, FrescoExamplesOpenAndViewWithoutCrash, |ctx| {
    use crate::fascia::{AppMessage, AppState};
    use crate::fenst::example::XplrExample;
    use std::path::PathBuf;

    let mut app = AppState::new();
    let reg = XplrExample::Registered();
    let mut fresco_uris = Vec::new();
    for idx in 0..reg.Len() {
        let ex = reg[idx];
        if ex.suite == "Fresco" {
            fresco_uris.push(format!("example://{}/{}", ex.suite, ex.name));
        }
    }
    jeeves_assert!(ctx, !fresco_uris.is_empty());

    for uri in fresco_uris {
        let _ = app.update(AppMessage::OpenFile(PathBuf::from(&uri)));
        let _ = app.view();
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, MathViewCommandAvailabilityBindingValidationAndAsyncEval, |ctx| {
    use crate::fascia::command::{CommandId, CommandRegistry};
    use crate::fascia::heist_bridge::HeistUiEvent;
    use crate::fascia::math_view::FrescoAction;
    use crate::fascia::output::JobStatus;
    use crate::fascia::tabs::TabKind;
    use crate::fascia::{AppMessage, AppState};
    use crate::fenst::fresco_properties::EvalResponse;
    use crate::fresco::{EvalCounters, EvalError};

    let mut app = AppState::new();

    // 1. Math commands are unavailable before a FrescoViewer tab is active
    let initial_ctx = app.CommandContext();
    jeeves_assert!(ctx, !initial_ctx.has_active_fresco);
    jeeves_assert!(ctx, !CommandRegistry::IsAvailable(CommandId::MATH_EVAL, &initial_ctx));
    jeeves_assert!(ctx, !CommandRegistry::IsAvailable(CommandId::MATH_EXPORT_TEXT, &initial_ctx));
    jeeves_assert!(ctx, !CommandRegistry::IsAvailable(CommandId::MATH_EXPORT_SVG, &initial_ctx));
    jeeves_assert!(ctx, !CommandRegistry::IsAvailable(CommandId::MATH_PLOT_2D, &initial_ctx));
    jeeves_assert!(ctx, !CommandRegistry::IsAvailable(CommandId::MATH_PLOT_3D, &initial_ctx));

    // 2. Open Math View -> all Math commands become available
    let _ = app.ExecuteCommand(CommandId::FILE_NEW_MATH);
    let tab = app.tab_manager.active_tab().expect("active Math tab");
    jeeves_assert_eq!(ctx, tab.kind, TabKind::FrescoViewer);
    let tab_id = tab.id;

    let math_ctx = app.CommandContext();
    jeeves_assert!(ctx, math_ctx.has_active_fresco);
    jeeves_assert!(ctx, CommandRegistry::IsAvailable(CommandId::MATH_EVAL, &math_ctx));
    jeeves_assert!(ctx, CommandRegistry::IsAvailable(CommandId::MATH_EXPORT_TEXT, &math_ctx));
    jeeves_assert!(ctx, CommandRegistry::IsAvailable(CommandId::MATH_EXPORT_SVG, &math_ctx));
    jeeves_assert!(ctx, CommandRegistry::IsAvailable(CommandId::MATH_PLOT_2D, &math_ctx));
    jeeves_assert!(ctx, CommandRegistry::IsAvailable(CommandId::MATH_PLOT_3D, &math_ctx));

    // 3. Invalid binding input clears previous numeric value and blocks evaluation
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::SetVarBinding("x".into(), 5.0)));
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::SetBindingInput("x".into(), "not_a_number".into())));
    {
        let viewer = app.Fresco(tab_id).unwrap();
        jeeves_assert!(ctx, viewer.FirstBindingError().is_some());
    }
    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    {
        let viewer = app.Fresco(tab_id).unwrap();
        jeeves_assert!(ctx, !viewer.IsEvaluating());
        jeeves_assert!(ctx, viewer.LastEvalResult().is_some_and(|r| r.is_err()));
    }

    // 4. Valid binding -> async Heist evaluation + stale/cancel rejection + completion
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::SetBindingInput("x".into(), "3.0".into())));
    jeeves_assert!(ctx, app.Fresco(tab_id).unwrap().FirstBindingError().is_none());

    let jobs_before = app.output.Jobs().Len();
    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), jobs_before + 1);
    let eval_job_id = app.Fresco(tab_id).unwrap().ActiveEvalJobId().expect("active eval job id");
    jeeves_assert!(ctx, app.Fresco(tab_id).unwrap().IsEvaluating());

    // Stale response (wrong revision) is rejected while keeping evaluation in-flight
    let stale_resp = EvalResponse {
        _DocumentId:        app.Fresco(tab_id).unwrap().Document().Id(),
        _DocumentRevision:  app.Fresco(tab_id).unwrap().Document().Revision() + 99,
        _BindingGeneration: 1,
        _RequestGeneration: 1,
        _RootIndex:         0,
        _Coords:            None,
        _Result:            Ok(999.0),
        _Counters:          EvalCounters::default(),
    };
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::FrescoEvalCompleted {
        tab_id,
        job_id: eval_job_id,
        response: stale_resp,
    }));
    jeeves_assert!(ctx, app.Fresco(tab_id).unwrap().LastEvalResult().is_none());

    // Cancel evaluation clears evaluating flag and marks job cancelled
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::CancelEvaluation));
    jeeves_assert!(ctx, !app.Fresco(tab_id).unwrap().IsEvaluating());
    jeeves_assert_eq!(ctx, app.output.GetJob(eval_job_id).unwrap().status, JobStatus::Cancelled);

    // View renders variable bindings row without panicking
    let _ = app.view();

    // 5. Export commands log output & update status
    let _ = app.ExecuteCommand(CommandId::MATH_EXPORT_TEXT);
    jeeves_assert!(ctx, app.Fresco(tab_id).unwrap().LastExportText().is_some_and(|r| r.is_ok()));
    jeeves_assert!(ctx, app.status_info.message.contains("Copied display text"));

    let _ = app.ExecuteCommand(CommandId::MATH_EXPORT_SVG);
    jeeves_assert!(ctx, app.Fresco(tab_id).unwrap().LastExportSvg().is_some_and(|r| r.is_ok()));
    jeeves_assert!(ctx, app.status_info.message.contains("Copied SVG"));

    // Supersession and tray cancellation retire the corresponding viewer job.
    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let oldJob = app.Fresco(tab_id).unwrap().ActiveEvalJobId().unwrap();
    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let newJob = app.Fresco(tab_id).unwrap().ActiveEvalJobId().unwrap();
    jeeves_assert_eq!(ctx, app.output.GetJob(oldJob).unwrap().status, JobStatus::Cancelled);
    let superseded = EvalResponse {
        _DocumentId:        app.Fresco(tab_id).unwrap().Document().Id(),
        _DocumentRevision:  app.Fresco(tab_id).unwrap().Document().Revision(),
        _BindingGeneration: 4,
        _RequestGeneration: 2,
        _RootIndex:         0,
        _Coords:            None,
        _Result:            Ok(999.0),
        _Counters:          EvalCounters::default(),
    };
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::FrescoEvalCompleted {
        tab_id,
        job_id: oldJob,
        response: superseded,
    }));
    jeeves_assert_eq!(ctx, app.Fresco(tab_id).unwrap().ActiveEvalJobId(), Some(newJob));
    let _ = app.update(AppMessage::CancelJob(newJob));
    jeeves_assert_eq!(ctx, app.output.GetJob(newJob).unwrap().status, JobStatus::Cancelled);
    jeeves_assert!(ctx, !app.Fresco(tab_id).unwrap().IsEvaluating());

    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let editedJob = app.Fresco(tab_id).unwrap().ActiveEvalJobId().unwrap();
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::SetBindingInput("x".into(), "4.0".into())));
    jeeves_assert_eq!(ctx, app.output.GetJob(editedJob).unwrap().status, JobStatus::Cancelled);

    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let revisionJob = app.Fresco(tab_id).unwrap().ActiveEvalJobId().unwrap();
    let revision = app.Fresco(tab_id).unwrap().Document().Revision();
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::ToggleEditMode));
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::SetEditBuffer("x + 1".into())));
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::CommitScalarEdit));
    jeeves_assert_eq!(ctx, app.Fresco(tab_id).unwrap().Document().Revision(), revision + 1);
    jeeves_assert_eq!(ctx, app.output.GetJob(revisionJob).unwrap().status, JobStatus::Cancelled);

    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let selectedJob = app.Fresco(tab_id).unwrap().ActiveEvalJobId().unwrap();
    let _ = app.update(AppMessage::Fresco(tab_id, FrescoAction::NextRoot));
    jeeves_assert_eq!(ctx, app.output.GetJob(selectedJob).unwrap().status, JobStatus::Cancelled);

    // Closing an active evaluation retires the job before a late completion arrives.
    let _ = app.ExecuteCommand(CommandId::MATH_EVAL);
    let eval_job_id = app.Fresco(tab_id).unwrap().ActiveEvalJobId().unwrap();
    let _ = app.update(AppMessage::CloseActiveTab);
    jeeves_assert_eq!(ctx, app.output.GetJob(eval_job_id).unwrap().status, JobStatus::Cancelled);
    let late_resp = EvalResponse {
        _DocumentId:        1,
        _DocumentRevision:  1,
        _BindingGeneration: 1,
        _RequestGeneration: 1,
        _RootIndex:         0,
        _Coords:            None,
        _Result:            Err(EvalError::Cancelled),
        _Counters:          EvalCounters::default(),
    };
    let _ = app.update(AppMessage::HeistEvent(HeistUiEvent::FrescoEvalCompleted {
        tab_id,
        job_id: eval_job_id,
        response: late_resp,
    }));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, LabyrinthExamplesInspectWaveformAndDecoderRunOnce, |ctx| {
    use crate::fascia::examples_workspace::{
        DetailViewMode, ExampleRunStatus, ExamplesWorkspaceAction, WorkspaceScreen,
    };
    use crate::fascia::heist_bridge::HeistUiEvent;
    use crate::fascia::output::JobStatus;

    let drainJob = |app: &mut AppState, targetJob: crate::fascia::output::JobId| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        loop {
            if let Some(event) = app.heist.PollTestEvent() {
                let finished = matches!(event, HeistUiEvent::Finished { job_id } if job_id == targetJob);
                let _ = app.update(AppMessage::HeistEvent(event));
                if finished {
                    return;
                }
            } else {
                assert!(std::time::Instant::now() < deadline, "Labyrinth example job did not finish");
                std::thread::yield_now();
            }
        }
    };

    let mut app = AppState::new();
    let rubeUri = "example://Labyrinth/AffineRubeReplayAndPublicationBudget";
    let decUri = "example://Labyrinth/DecoderTrainsBelowUniformAndCheckpointsReplay";
    let rubeIdx = app.examples_ws.Catalog().iter().position(|item| item.uri == rubeUri).unwrap();
    let decIdx = app.examples_ws.Catalog().iter().position(|item| item.uri == decUri).unwrap();

    // Opening Detail screen must not run any example job.
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::OpenDetail(rubeIdx)));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Detail(rubeIdx));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), 0);

    // 1. Opening Rube affine replay from Explorer runs it and opens Circuit + timing view.
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(PathBuf::from(rubeUri))));
    let rubeRunId = app.examples_ws.active_run_id.unwrap();
    let rubeJobId = app.examples_ws.runs[&rubeRunId].job_id;
    drainJob(&mut app, rubeJobId);
    let rubeRec = &app.examples_ws.runs[&rubeRunId];
    jeeves_assert_eq!(ctx, rubeRec.status, ExampleRunStatus::Passed);
    jeeves_assert_eq!(ctx, rubeRec.view_mode, DetailViewMode::Schematic);
    jeeves_assert!(ctx, rubeRec.schematic.is_some());
    jeeves_assert!(ctx, rubeRec.waveform.is_some());
    let JobStatus::Completed { result_uri: Some(rubeLink), .. } = &app.output.GetJob(rubeJobId).unwrap().status else {
        panic!("Labyrinth Rube example must emit an Output link");
    };
    let rubeLink = rubeLink.clone();

    let jobsBeforeBrowse = app.output.Jobs().Len();
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SwitchView(rubeRunId, DetailViewMode::ResultTree)));
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SwitchView(rubeRunId, DetailViewMode::Waveform)));
    let activeTabIdx = app.tab_manager.active_index().unwrap();
    app.close_tab_internal(activeTabIdx);
    let _ = app.update(AppMessage::OpenOutputLink(rubeLink));
    jeeves_assert_eq!(ctx, app.examples_ws.screen, WorkspaceScreen::Run(rubeRunId));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), jobsBeforeBrowse);

    // 2. Run Decoder training + checkpoint replay -> exposes loss, generated bytes, and stop reason cleanly.
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenFile(PathBuf::from(decUri))));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), jobsBeforeBrowse);
    let _ = app.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(decIdx)));
    let decRunId = app.examples_ws.active_run_id.unwrap();
    let decJobId = app.examples_ws.runs[&decRunId].job_id;
    drainJob(&mut app, decJobId);
    let decRec = &app.examples_ws.runs[&decRunId];
    jeeves_assert_eq!(ctx, decRec.status, ExampleRunStatus::Passed);
    jeeves_assert_eq!(ctx, decRec.view_mode, DetailViewMode::ResultTree);
    let preview = decRec.nodes[0].preview.as_deref().unwrap_or("");
    jeeves_assert!(ctx, preview.contains("Initial validation loss:"));
    jeeves_assert!(ctx, preview.contains("Final validation loss:"));
    jeeves_assert!(ctx, preview.contains("Generated bytes as text:"));
    jeeves_assert!(ctx, preview.contains("Generation stopped at"));
    jeeves_assert_eq!(ctx, app.output.Jobs().Len(), jobsBeforeBrowse + 1);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ExplorerFilterPlot2dZoomPanAndCaskPortInspection, |ctx| {
    use crate::fascia::plot2d::{Plot2dAction, Plot2dSeries, Plot2dState};
    use crate::fascia::properties::InspectedTarget;
    use crate::fascia::{Cask2dAction, PopupAction};

    let mut app = AppState::new();
    app.explorer.ensure_examples();
    app.explorer.ensure_settings();

    let _ = app.update(AppMessage::Explorer(ExplorerAction::SetFilter("rube".to_string())));
    jeeves_assert_eq!(ctx, app.explorer.filter_query, "rube");
    let _ = app.update(AppMessage::Explorer(ExplorerAction::SetFilter(String::new())));
    jeeves_assert_eq!(ctx, app.explorer.filter_query, "");

    // Popup MoveSelection must be ignored when modal is closed.
    let beforeIdx = app.popups.selected_index;
    let _ = app.update(AppMessage::Popup(PopupAction::MoveSelection(1)));
    jeeves_assert_eq!(ctx, app.popups.selected_index, beforeIdx);

    // Plot2d zoom and pan preserve anchor math and reset restores original domain.
    let mut plot = Plot2dState::New(
        "y = x",
        vec![Plot2dSeries {
            name:   "linear".to_string(),
            points: vec![[0.0, 0.0], [10.0, 10.0]],
            color:  iced::Color::WHITE,
        }],
        0.0,
        10.0,
    );
    let origSpan = plot.x_max - plot.x_min;
    let (origYMin, origYMax) = (plot.y_min, plot.y_max);
    plot.ProcessAction(Plot2dAction::Zoom { factor: 2.0, focus_nx: 0.5, focus_ny: 0.5 });
    jeeves_assert!(ctx, (plot.x_max - plot.x_min - origSpan * 0.5).abs() < 1e-6);
    jeeves_assert!(ctx, ((plot.x_min + plot.x_max) * 0.5 - 5.0).abs() < 1e-6);
    plot.ProcessAction(Plot2dAction::Pan { dx_frac: 0.2, dy_frac: 0.0 });
    jeeves_assert!(ctx, (plot.x_max - plot.x_min - origSpan * 0.5).abs() < 1e-6);
    jeeves_assert!(ctx, plot.x_min < 2.5);
    plot.ProcessAction(Plot2dAction::SetYMin("-2.5".to_string()));
    plot.ProcessAction(Plot2dAction::SetYMax("12.5".to_string()));
    jeeves_assert!(ctx, (plot.y_min - (-2.5)).abs() < 1e-6);
    jeeves_assert!(ctx, (plot.y_max - 12.5).abs() < 1e-6);
    plot.ProcessAction(Plot2dAction::ResetView);
    jeeves_assert!(ctx, (plot.x_min - 0.0).abs() < 1e-6);
    jeeves_assert!(ctx, (plot.x_max - 10.0).abs() < 1e-6);
    jeeves_assert!(ctx, (plot.y_min - origYMin).abs() < 1e-6);
    jeeves_assert!(ctx, (plot.y_max - origYMax).abs() < 1e-6);

    // Opening Cask2d schematic and selecting a node reports actual Pin and Net Connection counts into Properties.
    let _ = app.update(AppMessage::Explorer(ExplorerAction::OpenCask2d(PathBuf::from("example://Rube/DaddaMultiplier4x4"))));
    let tabId = app.tab_manager.active_tab().unwrap().id;
    let nodeIdxWithPins = {
        let viewer = app.Cask2d(tabId).unwrap();
        let layout = viewer.layout.as_ref().unwrap();
        layout.Nodes().iter().position(|node| {
            layout.Pins().iter().any(|pin| pin.ModuleName() == node.Name() && !pin.NetName().is_empty())
        }).unwrap()
    };
    let _ = app.update(AppMessage::Cask2d(tabId, Cask2dAction::SelectNode(Some(nodeIdxWithPins))));
    match app.properties.Target() {
        InspectedTarget::Circuit { ports, net_connections, .. } => {
            jeeves_assert!(ctx, *ports > 0);
            jeeves_assert!(ctx, *net_connections > 0);
        }
        other => panic!("Expected InspectedTarget::Circuit, got {:?}", other),
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fascia, ThemeAwareSignalColorContrast, |ctx| {
    use crate::fascia::signal_color::{SignalColor, SignalColorFor};

    for net in ["clk", "sum[0]", "carry_out", "affine_controller.state_busy"] {
        let dark = SignalColorFor(net, true);
        let light = SignalColorFor(net, false);
        jeeves_assert_eq!(ctx, dark, SignalColor(net));
        let lumDark = 0.2126 * dark.r + 0.7152 * dark.g + 0.0722 * dark.b;
        let lumLight = 0.2126 * light.r + 0.7152 * light.g + 0.0722 * light.b;
        jeeves_assert!(ctx, lumLight < lumDark, "Light-theme signal color must be deeper than dark-theme");
        jeeves_assert!(ctx, lumLight <= 0.65, "Light-theme signal color must maintain contrast on white");
    }
});

jeeves_test!(Fascia, WorkbenchSettingsFluxRoundTrip, |ctx| {
    use crate::fascia::settings::WorkbenchSettings;

    let dir = std::env::temp_dir().join(format!("trellis_settings_{}", std::process::id()));
    let path = dir.join("workbench_settings.tflx");
    let _ = std::fs::remove_dir_all(&dir);

    let mut app = AppState::new();
    let settings = WorkbenchSettings {
        theme:               FasciaTheme::LinuxDark,
        show_sidebar:        false,
        show_bottom_tray:    true,
        show_properties:     false,
        sidebar_width:       340.0,
        properties_width:    380.0,
        bottom_tray_height:  280.0,
        circuit_split_ratio: 0.65,
    };
    app.ApplySettings(&settings);
    let captured = app.CaptureSettings();
    jeeves_assert_eq!(ctx, captured, settings);
    captured.SaveTo(&path).unwrap();

    let loaded = WorkbenchSettings::LoadFrom(&path).unwrap();
    jeeves_assert_eq!(ctx, loaded, settings);

    let mut restored = AppState::new();
    restored.ApplySettings(&loaded);
    jeeves_assert_eq!(ctx, restored.theme, FasciaTheme::LinuxDark);
    jeeves_assert_eq!(ctx, restored.show_sidebar, false);
    jeeves_assert_eq!(ctx, restored.show_bottom_tray, true);
    jeeves_assert_eq!(ctx, restored.show_properties, false);
    jeeves_assert!(ctx, (restored.examples_ws.CircuitSplit() - 0.65).abs() < 1e-6);

    let _ = std::fs::remove_dir_all(&dir);
});

jeeves_test!(Fascia, WaveformFilterAndPinToTop, |ctx| {
    use crate::fascia::waveform::{WaveformAction, WaveformState};
    use crate::fenst::waveform::ParseWaveform;

    let vcd = "$timescale 1ns $end\n$scope module top $end\n$var wire 1 ! clk $end\n$var wire 4 \" bus_a $end\n$var wire 4 # sum_out $end\n$upscope $end\n$enddefinitions $end\n#0\n0!\nb0000 \"\nb0000 #\n#1\n1!\nb0011 \"\nb0011 #\n";
    let model: std::sync::Arc<dyn crate::fenst::waveform::WaveformModel> =
        ParseWaveform("vcd", vcd).unwrap().into();
    let mut state = WaveformState::New(model);
    jeeves_assert_eq!(ctx, state.VisibleSignalIndices(), vec![0, 1, 2]);

    state.Update(WaveformAction::TogglePin(2));
    jeeves_assert!(ctx, state.IsPinned(2));
    jeeves_assert_eq!(ctx, state.VisibleSignalIndices(), vec![2, 0, 1]);

    state.Update(WaveformAction::SetFilter("sum".to_string()));
    jeeves_assert_eq!(ctx, state.VisibleSignalIndices(), vec![2]);

    state.Update(WaveformAction::SetFilter(String::new()));
    state.Update(WaveformAction::TogglePin(2));
    jeeves_assert!(ctx, !state.IsPinned(2));
    jeeves_assert_eq!(ctx, state.VisibleSignalIndices(), vec![0, 1, 2]);
});

jeeves_test!(Fascia, ResponsiveLayoutRenderMatrix, |ctx| {
    use iced::advanced::renderer::{Headless, Renderer};
    use iced::advanced::{layout, widget::Tree};

    let mut app = AppState::new();
    let mut renderer = iced::futures::executor::block_on(
        iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(14.0), Some("tiny-skia")),
    )
    .unwrap();

    for theme in [
        FasciaTheme::WindowsLight,
        FasciaTheme::WindowsDark,
        FasciaTheme::LinuxLight,
        FasciaTheme::LinuxDark,
        FasciaTheme::VsCodeDark,
    ] {
        app.theme = theme;
        let palette = theme.palette();
        for show_sidebar in [true, false] {
            app.show_sidebar = show_sidebar;
            for (w, h) in [(1280.0_f32, 800.0_f32), (900.0_f32, 600.0_f32)] {
                let size = iced::Size::new(w, h);
                let mut view = app.view();
                let mut tree = Tree::new(view.as_widget());
                let node = view.as_widget_mut().layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(iced::Size::ZERO, size),
                );
                let bounds = node.bounds();
                jeeves_assert!(ctx, bounds.width > 0.0 && bounds.width <= w + 1.0);
                jeeves_assert!(ctx, bounds.height > 0.0 && bounds.height <= h + 1.0);
                let viewport = iced::Rectangle::with_size(size);
                renderer.reset(viewport);
                view.as_widget().draw(
                    &tree,
                    &mut renderer,
                    &app.theme(),
                    &iced::advanced::renderer::Style { text_color: palette.text_primary },
                    iced::advanced::Layout::new(&node),
                    iced::mouse::Cursor::Unavailable,
                    &viewport,
                );
            }
        }
    }
});

//-------------------------------------------------------------------------------------------------
