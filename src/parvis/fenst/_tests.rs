// _tests.rs -----------------------------------------------------------------------------------
use crate::fenst::cask::Cask;
use crate::fenst::cask_scene::{CaskScene, ViewBox};
use crate::fenst::{BranchXplr, FsBranch, FsLeaf, LeafXplr, Xplr, XplrRegistry};
use crate::{jeeves_assert, jeeves_assert_eq, jeeves_test};

// Fenst component tests and fixtures for the registered Cove/Rust test harnesses.

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!( Fenst, BoreApprovalAndUndo, |ctx| {
    use crate::fenst::host::{ HeadlessHost, HostRequest, HostResponse, WallRule };
    use crate::fleck::{ DimensionKind, SketchDimension, SketchDocument, SketchPoint as P, WallStatus };

    let mut host = HeadlessHost::New();
    let mut doc = SketchDocument::New();
    doc.AddCircle( P::ORIGIN, 10.0).unwrap();
    let     bore = doc.AddCircle( P::ORIGIN, 8.0).unwrap();
    doc.AddDimension( SketchDimension::New( 0, DimensionKind::Diametral, P::ORIGIN, P::New( 8.0, 0.0), 2.0, bore));
    let     rule = WallRule { model_id: 4, revision: doc.Revision(), minimum: 3.0, units: "mm".into() };
    host.OpenExtrusion( 4, doc, 8.0).unwrap();
    let     preview = |radius| HostRequest::PreviewBoreRadius { rule: rule.clone(), bore, radius };
    let     apply = |preview_id| HostRequest::ApplyBore { rule: rule.clone(), preview_id };
    let     HostResponse::BorePreview { preview_id: bad, can_apply: false, .. } = host.Handle( preview( 7.5))
        else { panic!( "A remaining shortfall must block approval"); };
    jeeves_assert!( ctx, matches!( host.Handle( apply( bad)), HostResponse::Rejected { .. }));
    let     HostResponse::BorePreview { preview_id: old, .. } = host.Handle( preview( 6.0))
        else { panic!( "Expected an initial preview"); };
    let     HostResponse::BorePreview { preview_id, before, candidate, can_apply: true, .. } = host.Handle( preview( 7.0))
        else { panic!( "Expected a verified preview"); };
    jeeves_assert!( ctx, matches!( host.Handle( apply( old)), HostResponse::Rejected { .. }));
    let     wrong = WallRule { minimum: 1.0, ..rule.clone() };
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::ApplyBore { rule: wrong, preview_id }),
                                   HostResponse::Rejected { .. }));
    jeeves_assert_eq!( ctx, host.Handle( HostRequest::InspectWalls( rule.clone())), HostResponse::Walls( before.clone()));
    jeeves_assert_eq!( ctx, host.Handle( apply( preview_id)), HostResponse::Walls( candidate.clone()));
    jeeves_assert!( ctx, matches!( host.Handle( apply( preview_id)), HostResponse::StaleModel { .. }));
    let     live = WallRule { revision: candidate.revision, ..rule.clone() };
    jeeves_assert_eq!( ctx, host.Handle( HostRequest::InspectWalls( live.clone())), HostResponse::Walls( candidate.clone()));
    jeeves_assert_eq!( ctx, candidate.checks[0].status, WallStatus::MeetsMinimum);
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::UndoBore( rule.clone())), HostResponse::StaleModel { .. }));
    let     HostResponse::Walls( restored) = host.Handle( HostRequest::UndoBore( live))
        else { panic!( "Expected the original diagnosis"); };
    jeeves_assert_eq!( ctx, restored.checks, before.checks);
    jeeves_assert!( ctx, restored.revision > candidate.revision);
    let     current = WallRule { revision: restored.revision, ..rule };
    jeeves_assert_eq!( ctx, host.Handle( HostRequest::InspectWalls( current.clone())), HostResponse::Walls( restored));
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::UndoBore( current)), HostResponse::Rejected { .. }));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fenst, ExtrusionWallPreviewIsIsolated, |ctx| {
    use crate::fenst::host::{ HeadlessHost, HostRequest, HostResponse, WallRule };
    use crate::fleck::{ SketchDocument, SketchPlane, SketchPoint as P, WallStatus };

    let mut host = HeadlessHost::New();
    let mut doc = SketchDocument::New();
    let mut frame = SketchPlane::Xz();
    frame._Origin = [1e9, 40.0, -1e9];
    doc.SetPlane( frame);
    let     outer = doc.AddCircle( P::ORIGIN, 10.0).unwrap();
    let     bore = doc.AddCircle( P::ORIGIN, 8.0).unwrap();
    let     rule = WallRule { model_id: 9, revision: doc.Revision(), units: "mm".into(), minimum: 3.0 };
    let     read = HostRequest::InspectWalls( rule.clone());
    let     edit = |rule, radius| HostRequest::PreviewBoreRadius { rule, bore, radius };
    jeeves_assert!( ctx, matches!( host.Handle( read.clone()), HostResponse::Rejected { .. }));
    host.OpenExtrusion( 9, doc.clone(), -8.0).unwrap();
    let     original = host.Handle( read.clone());
    let     HostResponse::Walls( report) = &original else { panic!( "Expected a wall report"); };
    let     check = report.checks[0];
    jeeves_assert_eq!( ctx, check.status, WallStatus::Thin);
    jeeves_assert_eq!( ctx, check.wall_point.Distance( check.bore_point), 2.0);
    let     stale = WallRule { revision: rule.revision - 1, ..rule.clone() };
    jeeves_assert!( ctx, matches!( host.Handle( edit( stale, 7.0)), HostResponse::StaleModel { .. }));
    let     other = WallRule { model_id: 10, ..rule.clone() };
    jeeves_assert!( ctx, matches!( host.Handle( edit( other, 7.0)), HostResponse::StaleModel { .. }));
    let     wrong = WallRule { units: "cm".into(), ..rule.clone() };
    jeeves_assert!( ctx, matches!( host.Handle( edit( wrong, 7.0)), HostResponse::Rejected { .. }));
    let     invalid = WallRule { minimum: f64::INFINITY, ..rule.clone() };
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::InspectWalls( invalid)), HostResponse::Rejected { .. }));
    let     wrongFace = HostRequest::PreviewBoreRadius { rule: rule.clone(), bore: outer, radius: 7.0 };
    jeeves_assert!( ctx, matches!( host.Handle( wrongFace), HostResponse::Rejected { .. }));
    jeeves_assert!( ctx, matches!( host.Handle( edit( rule.clone(), 10.0)), HostResponse::Rejected { .. }));
    jeeves_assert!( ctx, matches!( host.Handle( edit( rule.clone(), 12.0)), HostResponse::Rejected { .. }));
    let     HostResponse::BorePreview { base_revision, candidate, .. } = host.Handle( edit( rule.clone(), 7.0))
        else { panic!( "Expected a private candidate"); };
    jeeves_assert_eq!( ctx, base_revision, rule.revision);
    jeeves_assert_eq!( ctx, candidate.checks[0].status, WallStatus::MeetsMinimum);
    jeeves_assert_eq!( ctx, candidate.checks[0].measured, 3.0);
    jeeves_assert_eq!( ctx, candidate.checks[0].bore, check.bore);
    doc.Touch();
    jeeves_assert!( ctx, host.OpenExtrusion( 9, doc.clone(), 0.0).is_err());
    jeeves_assert_eq!( ctx, host.Handle( read.clone()), original);
    host.OpenExtrusion( 9, doc, -8.0).unwrap();
    jeeves_assert!( ctx, matches!( host.Handle( read), HostResponse::StaleModel { .. }));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, DaddaRecordingChecksInputBudgetAndCancellation, |ctx| {
    use crate::fenst::rube_resource::{DADDA_SETTLE_CYCLES, DaddaRunError, RecordDadda};

    let     stimulus = [(15, 15)].as_slice().into();
    let     limited = RecordDadda(stimulus, 1, || false);
    jeeves_assert!(ctx, matches!(limited, Err(DaddaRunError::Failed(error)) if error.contains("did not settle")));

    let     mut checks = 0;
    let     cancelled = RecordDadda(stimulus, DADDA_SETTLE_CYCLES, || {
        checks += 1;
        return checks == 3;
    });
    jeeves_assert!(ctx, matches!(cancelled, Err(DaddaRunError::Cancelled)));
    jeeves_assert_eq!(ctx, checks, 3);
    jeeves_assert!(ctx, matches!(RecordDadda(stimulus, DADDA_SETTLE_CYCLES, || true), Err(DaddaRunError::Cancelled)));

    for stimulus in [&[][..], &[(0, 0); 257][..], &[(0, 0), (4, 16)][..]] {
        jeeves_assert!(ctx, matches!(RecordDadda(stimulus.into(), DADDA_SETTLE_CYCLES, || false), Err(DaddaRunError::Failed(_))));
    }
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, FilesystemExplorer, XplrExample, |ctx| {
    let branch = FsBranch::New("src".to_string());
    let children = branch.Children().expect("src should be readable");
    jeeves_assert!(ctx, !children.IsEmpty());
    let leaf = FsLeaf::New("Cargo.toml".to_string());
    jeeves_assert!(ctx, leaf.IsLeaf());
    jeeves_assert_eq!(ctx, leaf.Extension(), "toml");
    let chunk = leaf.ReadChunk(0, 64)
                    .expect("Cargo.toml should be readable");
    jeeves_assert!(ctx, chunk.Content().contains("[package]"));
    jeeves_assert!(ctx, !chunk.IsEof());
    return Ok(Box::new(branch));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, SketchExample, |ctx| {
    use crate::fenst::{SketchDocument, SketchPoint, SketchXplr, Xplr};

    let mut doc = SketchDocument::New();
    let _ = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(120.0, 0.0));
    let _ = doc.AddLine(SketchPoint::New(120.0, 0.0), SketchPoint::New(120.0, 80.0));
    let _ = doc.AddLine(SketchPoint::New(120.0, 80.0), SketchPoint::New(0.0, 80.0));
    let _ = doc.AddLine(SketchPoint::New(0.0, 80.0), SketchPoint::New(0.0, 0.0));

    let _ = doc.AddCircle(SketchPoint::New(60.0, 40.0), 25.0);
    let _ = doc.AddArc(SketchPoint::New(60.0, 40.0),
                       15.0,
                       0.0,
                       std::f64::consts::PI);
    let _ = doc.AddEllipse(SketchPoint::New(60.0, 40.0), 35.0, 18.0, 0.0);
    jeeves_assert!(ctx, doc.EntityCount() >= 7);

    let xplr = SketchXplr::FromDocument(&doc, "MechanicalSketch", "example://Fenst/SketchExample");
    jeeves_assert_eq!(ctx, xplr.Name(), "MechanicalSketch");
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, ProviderRegistry, |ctx| {
    let registry = XplrRegistry::New();
    let (scheme, root) = registry.OpenRoot("file://src")
                                 .expect("file provider should open src");
    jeeves_assert_eq!(ctx, scheme, "file");
    jeeves_assert_eq!(ctx, root.Name(), "src");
    jeeves_assert!(ctx, root.ChildCount().expect("src count") > 0);
    jeeves_assert!(ctx, registry.OpenRoot("missing://root").is_err());
});

jeeves_test!(Fenst, FilesystemRootsXplrHierarchy, |ctx| {
    let registry = XplrRegistry::New();
    let (scheme, root) = registry.OpenRoot("file://")
                                 .expect("file provider should open root");
    jeeves_assert_eq!(ctx, scheme, "file");
    jeeves_assert_eq!(ctx, root.Name(), "Filesystem");
    jeeves_assert_eq!(ctx, root.Path(), "file://");
    let children = root.Children().expect("filesystem children");
    jeeves_assert!(ctx, !children.IsEmpty());
    #[cfg(target_os = "windows")]
    {
        let mut has_c = false;
        children.Traverse(|drive| {
                    if drive.Name() == "C:" {
                        has_c = true;
                        let drive_branch = drive.Branch().expect("drive branch");
                        let c_children = drive_branch.Children();
                        jeeves_assert!(ctx, c_children.is_ok());
                    }
                });
        jeeves_assert!(ctx, has_c);
    }
});

jeeves_test!(Fenst, SettingsXplrHierarchy, |ctx| {
    let registry = XplrRegistry::New();
    let (scheme, root) = registry.OpenRoot("settings://")
                                 .expect("settings provider should open root");
    jeeves_assert_eq!(ctx, scheme, "settings");
    jeeves_assert_eq!(ctx, root.Name(), "Settings");
    jeeves_assert_eq!(ctx, root.ChildCount().expect("category count"), 3);
    let categories = root.Children().expect("categories");
    jeeves_assert_eq!(ctx, categories.Len(), 3);
    jeeves_assert_eq!(ctx, categories[0].Name(), "Theme");
    jeeves_assert_eq!(ctx, categories[1].Name(), "Layout");
    jeeves_assert_eq!(ctx, categories[2].Name(), "System");

    let theme_branch = categories[0].Branch().expect("theme branch");
    jeeves_assert_eq!(ctx, theme_branch.ChildCount().expect("theme count"), 5);
    let themes = theme_branch.Children().expect("themes");
    jeeves_assert_eq!(ctx, themes[0].Name(), "WindowsDark");
    let leaf = themes[0].Leaf().expect("dark leaf");
    jeeves_assert_eq!(ctx, leaf.Extension(), "theme");
    let chunk = leaf.ReadChunk(0, 100).expect("read dark theme");
    jeeves_assert!(ctx, chunk.Content().contains("Windows Dark"));

    let system_branch = categories[2].Branch().expect("system branch");
    jeeves_assert_eq!(ctx, system_branch.ChildCount().expect("system count"), 3);
    let sys_children = system_branch.Children().expect("sys children");
    let mut has_sim_workers = false;
    sys_children.Traverse(|c| {
                    if c.Name() == "SimulationWorkers" {
                        has_sim_workers = true;
                    }
                });
    jeeves_assert!(ctx, has_sim_workers);
});

jeeves_test!(Fenst, ExamplesXplrHierarchy, |ctx| {
    let registry = XplrRegistry::New();
    let (scheme, root) = registry.OpenRoot("example://")
                                 .expect("example provider should open root");
    jeeves_assert_eq!(ctx, scheme, "example");
    jeeves_assert_eq!(ctx, root.Name(), "Examples");
    jeeves_assert!(ctx, root.ChildCount().expect("suite count") > 0);
    let suites = root.Children().expect("suites");
    let mut found_fenst = false;
    suites.Traverse(|s| {
              if s.Name() == "Fenst" {
                  found_fenst = true;
                  let examples = s.Branch()
                                  .expect("fenst suite branch")
                                  .Children()
                                  .expect("fenst examples");
                  jeeves_assert!(ctx, examples.Len() > 0);
                  let first = &examples[0];
                  jeeves_assert!(ctx, first.Branch().is_some());
                  let run_res = first.Branch().unwrap().Children();
                  jeeves_assert!(ctx, run_res.is_ok());
              }
          });
    jeeves_assert!(ctx, found_fenst);
});

//---------------------------------------------------------------------------------------------------------------------------------

/// Leaf explorer fixture with predictable metadata and content.
struct MockLeaf(&'static str);
impl Xplr for MockLeaf
{
    fn Name(&self) -> &str { self.0 }
    fn Path(&self) -> &str { self.0 }
    fn IsLeaf(&self) -> bool { true }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { return Some(self); }
}

impl LeafXplr for MockLeaf
{
    fn Size(&self) -> u64 { return self.0.len() as u64; }

    fn Extension(&self) -> &str { return "txt"; }

    // Read a bounded chunk of leaf content
    fn ReadChunk(&self, offset: u64, length: u32) -> Result<crate::fenst::StreamChunk, String>
    {
        let start = usize::try_from(offset).unwrap_or(usize::MAX)
                                           .min(self.0.len());
        let end = start.saturating_add(length as usize).min(self.0.len());
        return Ok(crate::fenst::StreamChunk::New(self.0.into(),
                                                 offset,
                                                 self.Size(),
                                                 self.0[start..end].into()));
    }
}

/// Branch explorer fixture with a fixed set of children.
struct MockBranch
{
    name:        &'static str,
    children_fn: fn() -> crate::silo::Buff<Box<dyn Xplr>>,
}
impl Xplr for MockBranch
{
    fn Name(&self) -> &str { self.name }
    fn Path(&self) -> &str { self.name }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
}
impl BranchXplr for MockBranch
{
    fn Children(&self) -> Result<crate::silo::Buff<Box<dyn Xplr>>, String>
    {
        Ok((self.children_fn)())
    }
    fn ChildCount(&self) -> Result<u32, String> { Ok((self.children_fn)().Len()) }
}

// Build mock tree
fn BuildMockTree() -> MockBranch
{
    // Make dir a
    fn make_dir_a() -> crate::silo::Buff<Box<dyn Xplr>>
    {
        let mut s = crate::silo::Stash::New();
        s.Push(Box::new(MockLeaf("FileA1")) as Box<dyn Xplr>);
        s.Push(Box::new(MockLeaf("FileA2")) as Box<dyn Xplr>);
        s.IntoBuff()
    }

    // Make dir b
    fn make_dir_b() -> crate::silo::Buff<Box<dyn Xplr>>
    {
        let mut s = crate::silo::Stash::New();
        s.Push(Box::new(MockLeaf("FileB1")) as Box<dyn Xplr>);
        s.IntoBuff()
    }

    // Make root
    fn make_root() -> crate::silo::Buff<Box<dyn Xplr>>
    {
        let mut s = crate::silo::Stash::New();
        s.Push(Box::new(MockBranch { name:        "DirA",
                                     children_fn: make_dir_a, }) as Box<dyn Xplr>);
        s.Push(Box::new(MockBranch { name:        "DirB",
                                     children_fn: make_dir_b, }) as Box<dyn Xplr>);
        s.Push(Box::new(MockLeaf("FileRoot")) as Box<dyn Xplr>);
        s.IntoBuff()
    }
    MockBranch { name:        "Root",
                 children_fn: make_root, }
}

jeeves_test!(Fenst, TraverseDepthFullOrder, |ctx| {
    let root = BuildMockTree();
    let mut events: Vec<(String, bool)> = Vec::new();
    let mut ancestor_paths: Vec<String> = Vec::new();

    root.TraverseDepth(|ancestors, enter| {
            let curr = ancestors.last().expect("must have current node");
            events.push((curr.Name().to_string(), enter));

            let path = ancestors.iter()
                                .map(|a| a.Name())
                                .collect::<Vec<_>>()
                                .join("/");
            if enter {
                ancestor_paths.push(path);
            }
            true
        });

    // Check complete preorder enter / postorder exit event sequence
    let expected_events = [
        ( "Root".to_string(), true),
        ( "DirA".to_string(), true),
        ( "FileA1".to_string(), true),   // Leaf: enter only, no exit call
        ( "FileA2".to_string(), true),   // Leaf: enter only, no exit call
        ( "DirA".to_string(), false),  // Branch: exit call
        ( "DirB".to_string(), true),
        ( "FileB1".to_string(), true),   // Leaf: enter only, no exit call
        ( "DirB".to_string(), false),  // Branch: exit call
        ( "FileRoot".to_string(), true), // Leaf: enter only, no exit call
        ( "Root".to_string(), false),  // Branch: exit call
    ];
    jeeves_assert_eq!(ctx, events.len(), expected_events.len());
    for (i, expected) in expected_events.iter().enumerate() {
        jeeves_assert_eq!(ctx, &events[i], expected);
    }

    // Check ancestor paths
    let expected_paths = ["Root",
                          "Root/DirA",
                          "Root/DirA/FileA1",
                          "Root/DirA/FileA2",
                          "Root/DirB",
                          "Root/DirB/FileB1",
                          "Root/FileRoot"];
    jeeves_assert_eq!(ctx, ancestor_paths.len(), expected_paths.len());
    for (i, expected) in expected_paths.iter().enumerate() {
        jeeves_assert_eq!(ctx, &ancestor_paths[i], expected);
    }
});

jeeves_test!(Fenst, XplrExampleRegistrationAndFailure, |ctx| {
    use crate::cove::{TestContext, TestKind};
    use crate::fenst::example::{XplrExample, XplrExampleResult};

    let examples = XplrExample::Registered();
    let mut found = false;
    examples.Traverse(|example| {
                if example.suite == "Fenst" && example.name == "XplrExampleProtocolDemo" {
                    found = true;
                    let root = example.Run().unwrap();
                    jeeves_assert_eq!(ctx, root.Name(), "XplrExampleProtocolDemo");
                    jeeves_assert_eq!(ctx, root.Branch().unwrap().ChildCount().unwrap(), 2);
                }
            });
    jeeves_assert!(ctx, found);
    let mut standard = false;
    inventory::iter::<crate::cove::TestCase>.into_iter()
                                            .for_each(|case| {
                                                if case.suite == "Fenst"
                                                   && case.name == "XplrExampleProtocolDemo"
                                                {
                                                    standard = case.kind == TestKind::Example;
                                                }
                                            });
    jeeves_assert!(ctx, standard);
    examples.USeg().Traverse(|index| {
                       if index > 0 {
                           let a = examples[index - 1];
                           let b = examples[index];
                           jeeves_assert!(ctx, (a.suite, a.name) <= (b.suite, b.name));
                       }
                   });

    // Failed assertion
    fn FailedAssertion(ctx: &mut TestContext) -> XplrExampleResult
    {
        jeeves_assert!(ctx, false);
        return Ok(Box::new(BuildMockTree()));
    }

    // Failed result
    fn FailedResult(_ctx: &mut TestContext) -> XplrExampleResult
    {
        return Err("Example error".into());
    }

    // Report the captured worker panic
    fn Panicked(_ctx: &mut TestContext) -> XplrExampleResult
    {
        panic!("Example panic");
    }
    let case = XplrExample { suite: "Fixture",
                             name:  "Failure",
                             func:  FailedAssertion, };
    jeeves_assert_eq!(ctx, case.Run().err().unwrap(), "1 assertion(s) failed");
    let case = XplrExample { func: FailedResult,
                             ..case };
    jeeves_assert_eq!(ctx, case.Run().err().unwrap(), "Example error");
    let case = XplrExample { func: Panicked,
                             ..case };
    jeeves_assert_eq!(ctx,
                      case.Run().err().unwrap(),
                      "Example panicked: Example panic");
});

jeeves_test!(Fenst, TraverseDepthPruneOnEntry, |ctx| {
    let root = BuildMockTree();
    let mut visited = Vec::new();

    root.TraverseDepth(|ancestors, enter| {
            let curr = ancestors.last().unwrap();
            visited.push((curr.Name().to_string(), enter));
            // Prune DirA on entry: should treat DirA as a leaf-node (no children, no exit call)
            if curr.Name() == "DirA" && enter {
                return false;
            }
            true
        });

    let expected = [("Root".to_string(), true),
                    ("DirA".to_string(), true), // Pruned on entry: treated as leaf, no exit call!
                    ("DirB".to_string(), true),
                    ("FileB1".to_string(), true),
                    ("DirB".to_string(), false),
                    ("FileRoot".to_string(), true),
                    ("Root".to_string(), false)];
    jeeves_assert_eq!(ctx, visited.len(), expected.len());
    for (i, exp) in expected.iter().enumerate() {
        jeeves_assert_eq!(ctx, &visited[i], exp);
    }
});

jeeves_test!(Fenst, TraverseDepthAbortOnExit, |ctx| {
    let root = BuildMockTree();
    let mut visited = Vec::new();

    root.TraverseDepth(|ancestors, enter| {
            let curr = ancestors.last().unwrap();
            visited.push((curr.Name().to_string(), enter));
            // Abort traversal on exit of DirA
            if curr.Name() == "DirA" && !enter {
                return false;
            }
            true
        });

    // Traversal should abort immediately upon DirA exit returning false.
    // DirB, FileRoot, and Root exit must never be visited.
    let expected = [
        ( "Root".to_string(), true),
        ( "DirA".to_string(), true),
        ( "FileA1".to_string(), true),
        ( "FileA2".to_string(), true),
        ( "DirA".to_string(), false),  // Aborted here
    ];
    jeeves_assert_eq!(ctx, visited.len(), expected.len());
    for (i, exp) in expected.iter().enumerate() {
        jeeves_assert_eq!(ctx, &visited[i], exp);
    }
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CaskLabelIntrinsicMeasurement, |ctx| {
    use crate::fenst::cask::{Cask, LayoutAndRenderCaskMut, Rect};

    let mut label = Cask::NewLabel("msg", "Hello").WithFontSize(10.0);
    let (w, h) = label.MeasureIntrinsic();
    // 5 chars * 10.0 * 0.55 = 27.5, line height = 10.0 * 1.25 = 12.5
    jeeves_assert_eq!(ctx, w, 27.5);
    jeeves_assert_eq!(ctx, h, 12.5);

    let commands = LayoutAndRenderCaskMut(&mut label, 50.0, 100.0);
    jeeves_assert_eq!(ctx, commands.len(), 1);
    jeeves_assert_eq!(ctx, label.Bounds(), Rect::New(50.0, 100.0, 27.5, 12.5));
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CaskHorizontalLayoutWithPaddingAndGap, |ctx| {
    use crate::fenst::cask::{Cask, LayoutAndRenderCaskMut, LayoutDirection, Padding, Rect, Sizing};

    let mut root =
        Cask::NewWindow("row").WithDirection(LayoutDirection::LeftToRight)
                              .WithPadding(Padding::Axes(10.0, 5.0))
                              .WithChildGap(8.0)
                              .WithChild(Cask::NewWindow("c1").WithSize(Sizing::Fixed(100.0),
                                                                        Sizing::Fixed(50.0)))
                              .WithChild(Cask::NewWindow("c2").WithSize(Sizing::Fixed(200.0),
                                                                        Sizing::Fixed(60.0)));

    let _ = LayoutAndRenderCaskMut(&mut root, 0.0, 0.0);

    // Parent fit: width = 100 + 200 + 8 (gap) + 20 (padding) = 328.0
    // Parent fit: height = max(50, 60) + 10 (padding) = 70.0
    jeeves_assert_eq!(ctx, root.Bounds(), Rect::New(0.0, 0.0, 328.0, 70.0));

    let children = root.Children();
    // c1 bounds: x = 10.0, y = 5.0, w = 100.0, h = 50.0
    jeeves_assert_eq!(ctx, children[0].Bounds(), Rect::New(10.0, 5.0, 100.0, 50.0));
    // c2 bounds: x = 10.0 + 100.0 + 8.0 = 118.0, y = 5.0, w = 200.0, h = 60.0
    jeeves_assert_eq!(ctx,
                      children[1].Bounds(),
                      Rect::New(118.0, 5.0, 200.0, 60.0));
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CaskVerticalLayoutWithPaddingAndGap, |ctx| {
    use crate::fenst::cask::{Cask, LayoutAndRenderCaskMut, LayoutDirection, Padding, Rect, Sizing};

    let mut root = Cask::NewWindow( "column")
        .WithDirection( LayoutDirection::TopToBottom)
        .WithPadding( Padding::All( 12.0))
        .WithChildGap( 4.0)
        .WithChild(
            Cask::NewWindow( "item1")
                .WithSize( Sizing::Fixed( 150.0), Sizing::Fixed( 30.0))
        )
        .WithChild(
            Cask::NewWindow( "item2")
                .WithSize( Sizing::Fixed( 180.0), Sizing::Fixed( 40.0))
        );

    let _ = LayoutAndRenderCaskMut(&mut root, 100.0, 50.0);

    // Parent fit: width = max(150, 180) + 24 (padding) = 204.0
    // Parent fit: height = 30 + 40 + 4 (gap) + 24 (padding) = 98.0
    jeeves_assert_eq!(ctx, root.Bounds(), Rect::New(100.0, 50.0, 204.0, 98.0));

    let children = root.Children();
    // item1: x = 112.0, y = 62.0, w = 150.0, h = 30.0
    jeeves_assert_eq!(ctx,
                      children[0].Bounds(),
                      Rect::New(112.0, 62.0, 150.0, 30.0));
    // item2: x = 112.0, y = 62.0 + 30.0 + 4.0 = 96.0, w = 180.0, h = 40.0
    jeeves_assert_eq!(ctx,
                      children[1].Bounds(),
                      Rect::New(112.0, 96.0, 180.0, 40.0));
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CaskGrowDistribution, |ctx| {
    use crate::fenst::cask::{Cask, LayoutAndRenderCaskMut, LayoutDirection, Padding, Rect, Sizing};

    let mut root = Cask::NewWindow( "grow_container")
        .WithDirection( LayoutDirection::LeftToRight)
        .WithPadding( Padding::All( 10.0))
        .WithChildGap( 10.0)
        .WithSize( Sizing::Fixed( 500.0), Sizing::Fixed( 300.0))
        .WithChild(
            Cask::NewWindow( "fixed_child")
                .WithSize( Sizing::Fixed( 100.0), Sizing::Fixed( 50.0))
        )
        .WithChild(
            Cask::NewWindow( "grow_child_1")
                .WithSize( Sizing::Grow, Sizing::Grow)
        )
        .WithChild(
            Cask::NewWindow( "grow_child_2")
                .WithSize( Sizing::Grow, Sizing::Fixed( 60.0))
        );

    let _ = LayoutAndRenderCaskMut(&mut root, 0.0, 0.0);

    // Inner width = 500 - 20 = 480.
    // Non-grow width = 100. Gaps = 2 * 10 = 20.
    // Remaining = 480 - 100 - 20 = 360.
    // Each of the 2 grow children gets 360 / 2 = 180.0 width!
    // Inner height = 300 - 20 = 280.
    // grow_child_1 cross grow height = 280.0.

    let children = root.Children();
    // fixed_child: x = 10.0, y = 10.0, w = 100.0, h = 50.0
    jeeves_assert_eq!(ctx,
                      children[0].Bounds(),
                      Rect::New(10.0, 10.0, 100.0, 50.0));
    // grow_child_1: x = 10 + 100 + 10 = 120.0, y = 10.0, w = 180.0, h = 280.0
    jeeves_assert_eq!(ctx,
                      children[1].Bounds(),
                      Rect::New(120.0, 10.0, 180.0, 280.0));
    // grow_child_2: x = 120 + 180 + 10 = 310.0, y = 10.0, w = 180.0, h = 60.0
    jeeves_assert_eq!(ctx,
                      children[2].Bounds(),
                      Rect::New(310.0, 10.0, 180.0, 60.0));
});

//---------------------------------------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CaskNestedClayWindowRenderCommands, |ctx| {
    use crate::fenst::cask::{
        Cask, CaskRenderCommand, Color, LayoutAndRenderCaskMut, LayoutDirection, Padding, Rect, Sizing,
    };

    // Multi-level Clay-style window layout:
    // Window (TopToBottom)
    //   ├── TitleBar (LeftToRight)
    //   │     ├── Title Label
    //   │     └── Close Button Label
    //   └── Body (LeftToRight)
    //         ├── Sidebar (TopToBottom)
    //         │     └── Nav Item Label
    //         └── Content (TopToBottom)
    //               └── Content Label

    let mut root = Cask::NewWindow( "Window")
        .WithDirection( LayoutDirection::TopToBottom)
        .WithSize( Sizing::Fixed( 400.0), Sizing::Fixed( 300.0))
        .WithPadding( Padding::All( 4.0))
        .WithChildGap( 4.0)
        .WithBackground( Color::Hex( 0x1E1E2E))
        .WithBorder( Color::Hex( 0x45475A), 1.0)
        .WithChild(
            Cask::NewWindow( "TitleBar")
                .WithDirection( LayoutDirection::LeftToRight)
                .WithSize( Sizing::Grow, Sizing::Fixed( 32.0))
                .WithPadding( Padding::Axes( 8.0, 4.0))
                .WithBackground( Color::Hex( 0x313244))
                .WithChild(
                    Cask::NewLabel( "TitleText", "Trellis Studio")
                        .WithTextColor( Color::WHITE)
                        .WithFontSize( 14.0)
                )
        )
        .WithChild(
            Cask::NewWindow( "Body")
                .WithDirection( LayoutDirection::LeftToRight)
                .WithSize( Sizing::Grow, Sizing::Grow)
                .WithChildGap( 4.0)
                .WithChild(
                    Cask::NewWindow( "Sidebar")
                        .WithSize( Sizing::Fixed( 100.0), Sizing::Grow)
                        .WithBackground( Color::Hex( 0x181825))
                        .WithPadding( Padding::All( 6.0))
                        .WithChild(
                            Cask::NewLabel( "NavFiles", "Files")
                                .WithTextColor( Color::Hex( 0xCDD6F4))
                                .WithFontSize( 12.0)
                        )
                )
                .WithChild(
                    Cask::NewWindow( "Content")
                        .WithSize( Sizing::Grow, Sizing::Grow)
                        .WithBackground( Color::Hex( 0x11111B))
                        .WithPadding( Padding::All( 8.0))
                        .WithChild(
                            Cask::NewLabel( "ContentText", "Editor Workspace")
                                .WithTextColor( Color::Hex( 0xA6ADC8))
                                .WithFontSize( 13.0)
                        )
                )
        );

    let commands = LayoutAndRenderCaskMut(&mut root, 10.0, 20.0);

    // Verify root window bounds
    jeeves_assert_eq!(ctx, root.Bounds(), Rect::New(10.0, 20.0, 400.0, 300.0));

    // Verify TitleBar: x = 14.0, y = 24.0, w = 400 - 8 = 392.0, h = 32.0
    let title_bar = &root.Children()[0];
    jeeves_assert_eq!(ctx, title_bar.Bounds(), Rect::New(14.0, 24.0, 392.0, 32.0));

    // Verify Body: x = 14.0, y = 24.0 + 32.0 + 4.0 = 60.0, w = 392.0, h = 300 - 8 - 32 - 4 = 256.0
    let body = &root.Children()[1];
    jeeves_assert_eq!(ctx, body.Bounds(), Rect::New(14.0, 60.0, 392.0, 256.0));

    // Verify Sidebar: x = 14.0, y = 60.0, w = 100.0, h = 256.0
    let sidebar = &body.Children()[0];
    jeeves_assert_eq!(ctx, sidebar.Bounds(), Rect::New(14.0, 60.0, 100.0, 256.0));

    // Verify Content: x = 14.0 + 100.0 + 4.0 = 118.0, y = 60.0, w = 392 - 100 - 4 = 288.0, h = 256.0
    let content = &body.Children()[1];
    jeeves_assert_eq!(ctx, content.Bounds(), Rect::New(118.0, 60.0, 288.0, 256.0));

    // Check emitted commands count and types
    jeeves_assert!(ctx, !commands.is_empty());

    // Verify first command is root Window background
    match &commands[0] {
        CaskRenderCommand::Rectangle { bounds, color, .. } => {
            jeeves_assert_eq!(ctx, *bounds, Rect::New(10.0, 20.0, 400.0, 300.0));
            jeeves_assert_eq!(ctx, *color, Color::Hex(0x1E1E2E));
        }
        _ => panic!("Expected Rectangle command for root background"),
    }

    // Verify second command is root Window border
    match &commands[1] {
        CaskRenderCommand::Border { bounds,
                                    color,
                                    width,
                                    .. } => {
            jeeves_assert_eq!(ctx, *bounds, Rect::New(10.0, 20.0, 400.0, 300.0));
            jeeves_assert_eq!(ctx, *color, Color::Hex(0x45475A));
            jeeves_assert_eq!(ctx, *width, 1.0);
        }
        _ => panic!("Expected Border command for root border"),
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CaskSceneLayoutInvariants, |ctx| {
    use crate::fenst::cask::Cask;
    use crate::fenst::cask_scene::CaskScene;
    use crate::silo::USeg;
    let mut branch = Cask::NewWindow("deep leaf");
    USeg::FromLen( 6).Traverse( |i| branch = Cask::NewWindow( format!( "level {i}")).WithChild( std::mem::replace( &mut branch, Cask::NewWindow( "unused"))));
    let mut root = Cask::NewWindow("root").WithChild(branch);
    USeg::FromLen( 20).Traverse( |i| root = std::mem::replace( &mut root, Cask::NewWindow( "unused")).WithChild( Cask::NewWindow( format!( "sibling {i}"))));
    let mut scene = CaskScene::FromRoot(&root).unwrap();
    scene.Layout(&std::sync::atomic::AtomicBool::new(false), |name| {
             [name.len() as f32 * 7.0, 20.0]
         })
         .unwrap();
    let nodes = scene.Nodes();
    jeeves_assert_eq!(ctx, scene.MaxDepth(), 8);
    jeeves_assert_eq!(ctx, nodes.Size(), 28);
    let mut zVariation = false;
    nodes.USeg().Traverse(|i| {
                    let node = &nodes[i];
                    let p = node.Origin();
                    let size = node.Size();
                    if node.IsLeaf() {
                        jeeves_assert_eq!(ctx, size[1], size[2]);
                    }
                    if node.Parent() != u32::MAX {
                        let parent = &nodes[node.Parent()];
                        USeg::FromLen(3).Traverse(|axis| {
                                            let a = axis as usize;
                                            jeeves_assert!(ctx, p[a] >= parent.Origin()[a]);
                                            jeeves_assert!(ctx,
                                                           p[a] + size[a]
                                                           <= parent.Origin()[a]
                                                              + parent.Size()[a]
                                                              + 0.001);
                                        });
                    }
                    USeg::WithLen(i + 1, nodes.Size() - i - 1).Traverse(|j| {
                        let other = &nodes[j];
                        if node.Depth() != other.Depth() {
                            return;
                        }
                        let mut disjoint = false;
                        USeg::FromLen(3).Traverse(|axis| {
                                            let a = axis as usize;
                                            disjoint |= p[a] + size[a] <= other.Origin()[a]
                                                        || other.Origin()[a] + other.Size()[a]
                                                           <= p[a];
                                        });
                        jeeves_assert!(ctx, disjoint, "Same-level casks must be disjoint");
                        if node.Parent() == other.Parent() {
                            zVariation |= p[2] != other.Origin()[2];
                        }
                    });
                });
    jeeves_assert!(ctx, zVariation, "Packing must use Z as well as Y");
    let bounds = scene.Bounds();
    scene.Layout(&std::sync::atomic::AtomicBool::new(false), |name| {
             [name.len() as f32 * 7.0, 20.0]
         })
         .unwrap();
    jeeves_assert_eq!(ctx, bounds, scene.Bounds());
    let labels = Cask::NewWindow("labels").WithChild(Cask::NewLabel("first", "First"))
                                          .WithChild(Cask::NewLabel("second", "Second"));
    let labelled = CaskScene::FromRoot(&labels).unwrap();
    let nodes = labelled.Nodes();
    jeeves_assert_eq!(ctx, nodes[0].Name(), "First\nSecond");
});

jeeves_test!(Fenst, CaskSceneReadsAllDepths, |ctx| {
    use crate::fenst::cask_scene::CaskScene;
    use crate::silo::{IArr, USeg};
    use std::sync::atomic::AtomicBool;
    /// Owns a unique test directory and removes it when the fixture drops, including during unwinding.
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture
    {
        // Release owned resources and finish scoped cleanup
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let path = std::env::temp_dir().join(format!(
        "trellis-cask-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                                    .unwrap()
                                    .as_nanos()
    ));
    std::fs::create_dir(&path).unwrap();
    let fixture = Fixture(path);
    let mut leaf = fixture.0.clone();
    USeg::FromLen(7).Traverse(|i| {
                        leaf.push(format!("d{i}"));
                        std::fs::create_dir(&leaf).unwrap();
                    });
    std::fs::write(leaf.join("leaf.txt"), "leaf").unwrap();
    USeg::FromLen(9).Traverse(|i| {
                        std::fs::write(fixture.0.join(format!("sibling-{i}.txt")), "").unwrap()
                    });
    let scene = CaskScene::Read(&fixture.0, &AtomicBool::new(false)).unwrap();
    jeeves_assert_eq!(ctx, scene.MaxDepth(), 9);
    jeeves_assert_eq!(ctx, scene.Nodes().Size(), 18);
    let mut deepest = 0;
    scene.Nodes()
         .Traverse(|node| deepest = deepest.max(node.Depth()));
    jeeves_assert_eq!(ctx, deepest, scene.MaxDepth());
    jeeves_assert_eq!(ctx, scene.Nodes()[0].Height(), 8);
    scene.Nodes().Traverse(|node| {
                     if node.IsLeaf() {
                         jeeves_assert_eq!(ctx, node.Height(), 0);
                     }
                 });
    jeeves_assert!(ctx,
                   CaskScene::Read(&fixture.0, &AtomicBool::new(true)).is_err());
    jeeves_assert!(ctx,
                   CaskScene::Read(&fixture.0.join("missing"), &AtomicBool::new(false)).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CaskSceneCancellationAndBudget, |ctx| {
    use crate::fenst::cask::Cask;
    use crate::fenst::cask_scene::{CaskScene, ICaskHierarchy};
    use crate::silo::USeg;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    /// Fixed hierarchy fixture used to check traversal and placement.
    struct Hierarchy<'a>
    {
        _Cancelled: &'a AtomicBool,
        _Visited:   AtomicU32,
        _CancelAt:  u32,
        _Width:     u32,
    }

    impl ICaskHierarchy for Hierarchy<'_>
    {
        type Node = u32;

        fn Label(&self, node: u32) -> String
        {
            self._Visited.fetch_add(1, Ordering::Relaxed);
            if node == self._CancelAt {
                self._Cancelled.store(true, Ordering::Release);
            }
            "node".into()
        }

        // Span children
        fn SpanChildren(&self, node: u32, mut visit: impl FnMut(u32) -> bool)
        {
            if node == 0 {
                USeg::FromLen(self._Width).Span(|index| visit(index + 1));
            }
        }
    }

    let cancelled = AtomicBool::new(false);
    let source = Hierarchy { _Cancelled: &cancelled,
                             _Visited:   AtomicU32::new(0),
                             _CancelAt:  2,
                             _Width:     100, };
    let result = CaskScene::FromHierarchy(&source, 0, &cancelled);
    jeeves_assert_eq!(ctx, result.unwrap_err(), "Loading cancelled.");
    jeeves_assert_eq!(ctx, source._Visited.load(Ordering::Relaxed), 3);
    cancelled.store(false, Ordering::Release);
    let source = Hierarchy { _Cancelled: &cancelled,
                             _Visited:   AtomicU32::new(0),
                             _CancelAt:  u32::MAX,
                             _Width:     100_000, };
    let result = CaskScene::FromHierarchy(&source, 0, &cancelled);
    jeeves_assert!(ctx, result.unwrap_err().contains("100,000"));
    jeeves_assert_eq!(ctx, source._Visited.load(Ordering::Relaxed), 100_000);
    let atLimit = Hierarchy { _Cancelled: &cancelled,
                              _Visited:   AtomicU32::new(0),
                              _CancelAt:  u32::MAX,
                              _Width:     99_999, };
    let scene = CaskScene::FromHierarchy(&atLimit, 0, &cancelled).unwrap();
    jeeves_assert_eq!(ctx, scene.Nodes().Size(), 100_000);
    drop(scene);
    let root = Cask::NewWindow("root").WithChild(Cask::NewWindow("first"))
                                      .WithChild(Cask::NewWindow("second"));
    let mut scene = CaskScene::FromRoot(&root).unwrap();
    let mut measured = 0;
    let result = scene.Layout(&cancelled, |_| {
                          measured += 1;
                          cancelled.store(true, Ordering::Release);
                          [20.0; 2]
                      });
    jeeves_assert_eq!(ctx, result.unwrap_err(), "Loading cancelled.");
    jeeves_assert_eq!(ctx, measured, 1);
    let result = scene.Layout(&cancelled,
                              |_| panic!("Cancelled layout must not measure text"));
    jeeves_assert_eq!(ctx, result.unwrap_err(), "Loading cancelled.");
    cancelled.store(false, Ordering::Release);
    scene.Layout(&cancelled, |_| [20.0; 2]).unwrap();
    jeeves_assert!(ctx, scene.Bounds().1.iter().all(|size| *size > 0.0));
    cancelled.store(true, Ordering::Release);
    let result = CaskScene::FromHierarchy(&source, 0, &cancelled);
    jeeves_assert_eq!(ctx, result.unwrap_err(), "Loading cancelled.");
    jeeves_assert_eq!(ctx, source._Visited.load(Ordering::Relaxed), 100_000);
});

jeeves_test!(Fenst, CaskSceneViewBoxAndUnfurling, |ctx| {
    use std::sync::atomic::AtomicBool;

    // 1. Verify ViewBox depth is 100x max view dimension.
    let vb = ViewBox::New([800.0, 600.0], [0.0; 3], 1.0);
    jeeves_assert_eq!(ctx, vb.ViewSize(), [800.0, 600.0]);
    jeeves_assert_eq!(ctx, vb.MaxViewDimension(), 800.0);
    jeeves_assert_eq!(ctx, vb.Depth(), 800.0 * 100.0);
    jeeves_assert_eq!(ctx, vb.ScaleViewToWorld(), 1.0);
    jeeves_assert_eq!(ctx, vb.ScaleWorldToView(), 1.0);
    jeeves_assert_eq!(ctx,
                      vb.GpuMemoryThreshold(),
                      ViewBox::DEFAULT_GPU_MEMORY_THRESHOLD_BYTES);

    // 2. Verify scale applied to the world box of objects.
    let zoomed = ViewBox::New([800.0, 600.0], [0.0; 3], 0.5);
    jeeves_assert_eq!(ctx, zoomed.ScaleWorldToView(), 2.0);
    let (_scaled_orig, scaled_sz) = zoomed.ScaledWorldBox([10.0, 20.0, 0.0], [100.0, 50.0, 30.0]);
    jeeves_assert_eq!(ctx, scaled_sz, [200.0, 100.0, 60.0]);
    jeeves_assert_eq!(ctx, zoomed.ResolutionPixels([100.0, 50.0, 30.0]), 200.0);

    // 3. Verify sub-pixel resolution test (< few pixels, default threshold 3.0).
    jeeves_assert!(ctx, !vb.ShouldUnfurl([0.0; 3], [1.0, 1.0, 1.0]));
    jeeves_assert_eq!(ctx, vb.ResolutionPixels([1.0, 1.0, 1.0]), 1.0);
    jeeves_assert!(ctx, vb.ShouldUnfurl([0.0; 3], [10.0, 10.0, 10.0]));

    // 4. Verify out-of-viewbox culling.
    jeeves_assert!(ctx,
                   !vb.ShouldUnfurl([5000.0, 5000.0, 0.0], [50.0, 50.0, 50.0]));

    // 5. Test CaskScene unfurling on a hierarchical tree.
    let tiny_leaf = Cask::NewWindow("great_grandchild");
    let tiny_parent = Cask::NewWindow("tiny").WithChild(tiny_leaf);
    let child1 = Cask::NewWindow("child1").WithChild(Cask::NewWindow("grandchild1a"))
                                          .WithChild(tiny_parent);
    let child2 = Cask::NewWindow("child2_offscreen").WithChild(Cask::NewWindow("grandchild2a"));
    let root = Cask::NewWindow("root").WithChild(child1).WithChild(child2);

    let mut scene = CaskScene::FromRoot(&root).unwrap();
    scene.Layout(&AtomicBool::new(false), |name| {
             if name == "tiny" {
                 [0.5, 0.5]
             } else if name == "child2_offscreen" {
                 [100.0, 20.0]
             } else {
                 [80.0, 20.0]
             }
         })
         .unwrap();

    let full_count = scene.Nodes().Size();
    jeeves_assert!(ctx, full_count >= 6);

    // Sub-pixel pruning: calibrate threshold between child and root
    let root_size = scene.Nodes()[0].Size()[0].max(scene.Nodes()[0].Size()[1]);
    let child_size = scene.Nodes()[1].Size()[0].max(scene.Nodes()[1].Size()[1]);
    let threshold = (child_size + root_size) * 0.5;
    let zoomed_out_vb = ViewBox::New( [800.0, 600.0], scene.Nodes()[0].Origin(), 1.0)
        .WithMinPixelThreshold( threshold );
    let unfurled_subpixel = scene.Unfurl(&zoomed_out_vb, &AtomicBool::new(false))
                                 .unwrap();
    jeeves_assert!(ctx,
                   unfurled_subpixel.Nodes().Size() < full_count,
                   "Sub-pixel entities must not unfurl");

    // Off-screen pruning: viewbox tightly bounds child1 so child2 is offscreen
    let child1_node = &scene.Nodes()[1];
    let child1_orig = child1_node.Origin();
    let offscreen_vb = ViewBox::New([20.0, 20.0], child1_orig, 1.0).WithMinPixelThreshold(0.0);
    let unfurled_offscreen = scene.Unfurl(&offscreen_vb, &AtomicBool::new(false))
                                  .unwrap();
    jeeves_assert!(ctx,
                   unfurled_offscreen.Nodes().Size() < full_count,
                   "Offscreen entities must not unfurl");
    jeeves_assert_eq!(ctx, unfurled_offscreen.Bounds(), scene.Bounds());
    jeeves_assert!(ctx, unfurled_offscreen.MaxDepth() <= scene.MaxDepth());
    jeeves_assert!(ctx, !unfurled_offscreen.Nodes()[0].IsLeaf());

    // 6. GPU memory threshold capping:
    // With budget for only 3 nodes, the tree unfurls only down to the budget limit
    let budget_bytes = 3 * ViewBox::GPU_BYTES_PER_NODE;
    let gpu_capped_vb = ViewBox::New( [800.0, 600.0], scene.Nodes()[0].Origin(), 1.0)
        .WithMinPixelThreshold( 0.0)
        .WithGpuMemoryThreshold( budget_bytes );
    jeeves_assert_eq!(ctx, gpu_capped_vb.MaxNodesForGpuBudget(), 3);
    let unfurled_gpu = scene.Unfurl(&gpu_capped_vb, &AtomicBool::new(false))
                            .unwrap();
    jeeves_assert!(ctx,
                   unfurled_gpu.Nodes().Size() <= 3,
                   "Unfurled node count must respect GPU memory threshold");
    jeeves_assert!(ctx, unfurled_gpu.Nodes().Size() < full_count);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, Cask2dLayoutModesOnMockXplrTree, |ctx| {
    use crate::fenst::cask2d::{Cask2dLayoutMode, Cask2dOptions, LayoutXplr2d};

    let root = BuildMockTree();

    // 1. NestedBoxes layout
    let mut opts = Cask2dOptions::New().WithMode(Cask2dLayoutMode::NestedBoxes)
                                       .WithOrigin(50.0, 50.0);
    let layout_boxes = LayoutXplr2d(&root, &opts).expect("nested boxes layout");
    jeeves_assert_eq!(ctx, layout_boxes.NodeCount(), 7); // Root, DirA (FileA1, FileA2), DirB (FileB1), FileRoot
    jeeves_assert!(ctx, layout_boxes.Bounds().width > 0.0);
    jeeves_assert!(ctx, layout_boxes.Bounds().height > 0.0);
    jeeves_assert!(ctx, layout_boxes.CaskTree().is_some());
    jeeves_assert!(ctx, !layout_boxes.Commands().is_empty());

    // Test queries
    let root_node = layout_boxes.FindNodeByName("Root").expect("find Root");
    jeeves_assert_eq!(ctx, root_node.depth, 0);
    jeeves_assert!(ctx, !root_node.is_leaf);
    jeeves_assert_eq!(ctx, root_node.children_indices.len(), 3);

    let file_a1 = layout_boxes.FindNodeByName("FileA1").expect("find FileA1");
    jeeves_assert_eq!(ctx, file_a1.depth, 2);
    jeeves_assert!(ctx, file_a1.is_leaf);

    // Test point collision
    let hit = layout_boxes.FindNodeAt(file_a1.Center());
    jeeves_assert!(ctx, hit.is_some());
    jeeves_assert_eq!(ctx, hit.unwrap().name, "FileA1");

    // 2. HorizontalTree layout
    opts.mode = Cask2dLayoutMode::HorizontalTree;
    let layout_htree = LayoutXplr2d(&root, &opts).expect("horizontal tree layout");
    jeeves_assert_eq!(ctx, layout_htree.NodeCount(), 7);
    jeeves_assert!(ctx, layout_htree.Bounds().width > 0.0);
    let r_node = layout_htree.FindNodeByName("Root").unwrap();
    let da_node = layout_htree.FindNodeByName("DirA").unwrap();
    let fa1_node = layout_htree.FindNodeByName("FileA1").unwrap();
    jeeves_assert!(ctx, da_node.bounds.x > r_node.bounds.x);
    jeeves_assert!(ctx, fa1_node.bounds.x > da_node.bounds.x);

    // 3. VerticalTree layout
    opts.mode = Cask2dLayoutMode::VerticalTree;
    let layout_vtree = LayoutXplr2d(&root, &opts).expect("vertical tree layout");
    jeeves_assert_eq!(ctx, layout_vtree.NodeCount(), 7);
    let r_v = layout_vtree.FindNodeByName("Root").unwrap();
    let da_v = layout_vtree.FindNodeByName("DirA").unwrap();
    let fa1_v = layout_vtree.FindNodeByName("FileA1").unwrap();
    jeeves_assert!(ctx, da_v.bounds.y > r_v.bounds.y);
    jeeves_assert!(ctx, fa1_v.bounds.y > da_v.bounds.y);

    // 4. IndentedList layout
    opts.mode = Cask2dLayoutMode::IndentedList;
    let layout_list = LayoutXplr2d(&root, &opts).expect("indented list layout");
    jeeves_assert_eq!(ctx, layout_list.NodeCount(), 7);
    jeeves_assert!(ctx, !layout_list.Commands().is_empty());
});

jeeves_test!(Fenst, Cask2dFromSettingsAndExamplesUri, |ctx| {
    use crate::fenst::cask2d::{Cask2dLayout, Cask2dLayoutMode, Cask2dOptions};

    let opts = Cask2dOptions::New().WithMode(Cask2dLayoutMode::HorizontalTree)
                                   .WithMaxDepth(3);

    // 1. settings:// layout
    let settings_layout = Cask2dLayout::FromUri("settings://", &opts).expect("layout settings");
    jeeves_assert!(ctx, settings_layout.NodeCount() >= 4);
    jeeves_assert!(ctx, settings_layout.FindNodeByName("Theme").is_some());
    jeeves_assert!(ctx, settings_layout.FindNodeByName("WindowsDark").is_some());

    // 2. example:// layout
    let examples_layout = Cask2dLayout::FromUri("example://", &opts).expect("layout examples");
    jeeves_assert!(ctx, examples_layout.NodeCount() >= 2);
    jeeves_assert!(ctx, examples_layout.FindNodeByName("Examples").is_some());
});

jeeves_test!(Fenst, Cask2dMaxDepthPruning, |ctx| {
    use crate::fenst::cask2d::{Cask2dLayout, Cask2dOptions};

    let root = BuildMockTree();

    // Depth 0: only Root
    let opts0 = Cask2dOptions::New().WithMaxDepth(0);
    let layout0 = Cask2dLayout::FromXplr(&root, &opts0).unwrap();
    jeeves_assert_eq!(ctx, layout0.NodeCount(), 1);

    // Depth 1: Root + direct children (DirA, DirB, FileRoot) = 4
    let opts1 = Cask2dOptions::New().WithMaxDepth(1);
    let layout1 = Cask2dLayout::FromXplr(&root, &opts1).unwrap();
    jeeves_assert_eq!(ctx, layout1.NodeCount(), 4);

    // Depth 2: All 7 nodes
    let opts2 = Cask2dOptions::New().WithMaxDepth(2);
    let layout2 = Cask2dLayout::FromXplr(&root, &opts2).unwrap();
    jeeves_assert_eq!(ctx, layout2.NodeCount(), 7);
});

//-------------------------------------------------------------------------------------------------
// Classical 2D Circuit Schematic & 3D Circuit CaskScene via generic CircuitXplr
jeeves_test!(
             Fenst,
             CircuitSchematicClassicalLayoutAndManhattanRouting,
             |ctx| {
                 use crate::fenst::cask::CaskRenderCommand;
                 use crate::fenst::cask_scene::CaskScene;
                 use crate::fenst::cask2d::{Cask2dLayout, Cask2dLayoutMode, Cask2dOptions};
                 use crate::fenst::xplr::{
                     CircuitXplr, PortDescriptor, PortDirection, WireDescriptor, Xplr,
                 };
                 use std::sync::atomic::AtomicBool;

                 /// Small gate fixture used to exercise circuit inspection and layout.
                 struct MockGate
    {
                     name: &'static str,
                     kind: &'static str,
                 }
                 impl Xplr for MockGate
                 {
        fn Name(&self) -> &str { self.name }
        fn Path(&self) -> &str { self.name }
        fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
    }
                 impl CircuitXplr for MockGate
                 {
        fn ComponentType(&self) -> &str { self.kind }
        fn Ports(&self) -> Vec<PortDescriptor>
        {
            vec![PortDescriptor::New("in0", PortDirection::In),
                 PortDescriptor::New("in1", PortDirection::In),
                 PortDescriptor::New("out", PortDirection::Out),]
        }
        fn Wires(&self) -> Vec<WireDescriptor> { Vec::new() }
        fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>> { Vec::new() }
    }

                 /// Circuit fixture exposing deterministic ports and connections.
                 struct MockCircuit;
                 impl Xplr for MockCircuit
                 {
        fn Name(&self) -> &str { "ALU" }
        fn Path(&self) -> &str { "ALU" }
        fn Circuit(&self) -> Option<&dyn CircuitXplr> { Some(self) }
    }
                 impl CircuitXplr for MockCircuit
                 {
        fn ComponentType(&self) -> &str { "Module" }
        fn Ports(&self) -> Vec<PortDescriptor>
        {
            vec![PortDescriptor::New("a", PortDirection::In),
                 PortDescriptor::New("b", PortDirection::In),
                 PortDescriptor::New("res", PortDirection::Out),]
        }
        fn Wires(&self) -> Vec<WireDescriptor>
        {
            vec![WireDescriptor::New("ALU", "a", "G1", "in0"),
                 WireDescriptor::New("ALU", "b", "G1", "in1"),
                 WireDescriptor::New("G1", "out", "G2", "in0"),
                 WireDescriptor::New("ALU", "b", "G2", "in1"),
                 WireDescriptor::New("G2", "out", "ALU", "res"),]
        }
        fn Submodules(&self) -> Vec<Box<dyn CircuitXplr + '_>>
        {
            vec![Box::new(MockGate { name: "G1",
                                     kind: "AND", }),
                 Box::new(MockGate { name: "G2",
                                     kind: "OR", }),]
        }
    }

                 let circuit = MockCircuit;

                 // 1. Classical 2D Schematic
                 let opts = Cask2dOptions::New().WithMode(Cask2dLayoutMode::CircuitSchematic);
                 let layout = Cask2dLayout::FromCircuit(&circuit, &opts);

                 // Root + 2 gates = 3 nodes
                 jeeves_assert_eq!(ctx, layout.NodeCount(), 3);
                 let g1 = layout.Nodes().iter().find(|n| n.Name() == "G1").unwrap();
                 let g2 = layout.Nodes().iter().find(|n| n.Name() == "G2").unwrap();
                 // G1 drives G2, so G1 must be staged to the left of G2
                 jeeves_assert!(ctx, g1.Bounds().x < g2.Bounds().x);

                 // Verify orthogonal Manhattan wire routing commands
                 let mut line_count = 0;
                 for cmd in layout.Commands() {
                     if matches!(cmd, CaskRenderCommand::Line { .. }) {
                         line_count += 1;
                     }
                 }
                 jeeves_assert!(ctx, line_count >= 5);

                 // 2. 3D Circuit Scene
                 let scene = CaskScene::FromCircuit(&circuit, &AtomicBool::new(false)).unwrap();
                 jeeves_assert!(ctx, scene.Nodes().Size() >= 3);
             }
);

//-------------------------------------------------------------------------------------------------
jeeves_test!(Fenst, Cask2dCircuitSchematicFromExampleUri, |ctx| {
    use crate::fenst::cask::CaskRenderCommand;
    use crate::fenst::cask2d::{Cask2dLayout, Cask2dLayoutMode, Cask2dOptions};

    let opts = Cask2dOptions::New().WithMode(Cask2dLayoutMode::CircuitSchematic);
    let layout =
        Cask2dLayout::FromUri("example://Rube/Adder8Example/Bit0", &opts).expect("layout example");

    // FullAdder root + 3 submodules = 4 nodes
    jeeves_assert_eq!(ctx, layout.NodeCount(), 4);
    jeeves_assert_eq!(ctx, layout.Nodes()[0].Name(), "Bit0");

    // Classical topological column staging: HA1 (left) < HA2 (mid) < Or (right)
    let ha1 = layout.Nodes()
                    .iter()
                    .find(|n| n.Name().contains("HA1"))
                    .unwrap();
    let ha2 = layout.Nodes()
                    .iter()
                    .find(|n| n.Name().contains("HA2"))
                    .unwrap();
    let or_gate = layout.Nodes()
                        .iter()
                        .find(|n| n.Name().contains("Or"))
                        .unwrap();

    jeeves_assert!(ctx, ha1.Bounds().x < ha2.Bounds().x);
    jeeves_assert!(ctx, ha2.Bounds().x < or_gate.Bounds().x);

    // Verify wire lines and soldered junction dots
    let mut line_count = 0;
    let mut dot_count = 0;
    for cmd in layout.Commands() {
        match cmd {
            CaskRenderCommand::Line { .. } => line_count += 1,
            CaskRenderCommand::Rectangle { corner_radius,
                                           bounds,
                                           .. } if *corner_radius == 3.0 && bounds.width == 6.0 => {
                dot_count += 1;
            }
            _ => {}
        }
    }
    jeeves_assert!(ctx, line_count >= 8);
    jeeves_assert!(ctx, dot_count >= 1);

    // Karst Top-Level System Schematic
    let karst_system = Cask2dLayout::FromUri("example://Karst/System", &opts).expect("layout karst top-level system");
    // Top-level Karst root + 8 hosts + 1 KarstModule + 8 MemChans = 18 nodes
    jeeves_assert_eq!(ctx,
                      karst_system.NodeCount(),
                      18,
                      "Karst top-level schematic must have 8 hosts, 1 KarstModule, and 8 MemChans");
    jeeves_assert_eq!(ctx, karst_system.Nodes()[0].Name(), "Karst");
    let km = karst_system.Nodes()
                         .iter()
                         .find(|n| n.Name() == "KarstModule")
                         .expect("KarstModule must exist");

    // All 8 Hosts must be on the LEFT (x < KarstModule.x)
    for i in 0..8 {
        let name = format!("Host {}", i);
        let host = karst_system.Nodes().iter().find(|n| n.Name() == name);
        jeeves_assert!(ctx, host.is_some(), "Karst must contain Host");
        jeeves_assert!(ctx,
                       host.unwrap().Bounds().x < km.Bounds().x,
                       "Host must be on the left of KarstModule");
    }

    // All 8 DDR5 Memory Channels must be on the RIGHT (x > KarstModule.x)
    for i in 0..8 {
        let name = format!("MemChan {}", i);
        let mc = karst_system.Nodes().iter().find(|n| n.Name() == name);
        jeeves_assert!(ctx, mc.is_some(), "Karst must contain MemChan");
        jeeves_assert!(ctx,
                       km.Bounds().x < mc.unwrap().Bounds().x,
                       "MemChan must be on the right of KarstModule");
    }

    // Check Karst system level wire lines and pin triangles
    let mut system_lines = 0;
    let mut system_triangles = 0;
    for cmd in karst_system.Commands() {
        match cmd {
            CaskRenderCommand::Line { .. } => system_lines += 1,
            CaskRenderCommand::Triangle { .. } => system_triangles += 1,
            _ => {}
        }
    }
    jeeves_assert!(ctx,
                   system_lines >= 10,
                   "Karst system must route Karst-level interconnect wires");
    jeeves_assert!(ctx,
                   system_triangles >= 10,
                   "InPorts and OutPorts must display triangles/arrowheads");

    // Karst Die2 Submodule Schematic under KarstModule
    let karst_die2 = Cask2dLayout::FromUri("example://Karst/System/KarstModule/Die2Circuit", &opts).expect("layout karst die2");
    // Die2 root + 1 die leaf component (NoC 1) = 2 nodes
    jeeves_assert_eq!(ctx,
                      karst_die2.NodeCount(),
                      2,
                      "Die2Circuit must show strictly its 1 submodule (NoC 1)");
    jeeves_assert_eq!(ctx, karst_die2.Nodes()[0].Name(), "Die2Circuit");
    let mut die2_lines = 0;
    let mut die2_triangles = 0;
    for cmd in karst_die2.Commands() {
        match cmd {
            CaskRenderCommand::Line { .. } => die2_lines += 1,
            CaskRenderCommand::Triangle { .. } => die2_triangles += 1,
            _ => {}
        }
    }
    jeeves_assert!(ctx,
                   die2_lines >= 10,
                   "Die2Circuit must have intra-die wire lines");
    jeeves_assert!(ctx,
                   die2_triangles >= 10,
                   "Die2Circuit InPorts and OutPorts must have triangles");

    // Karst Die1 Submodule Schematic under KarstModule
    let karst_die1 = Cask2dLayout::FromUri("example://Karst/System/KarstModule/Die1Circuit", &opts).expect("layout karst die1");
    jeeves_assert_eq!(ctx,
                      karst_die1.NodeCount(),
                      2,
                      "Die1Circuit must show strictly its 1 submodule (NoC 0)");
    jeeves_assert_eq!(ctx, karst_die1.Nodes()[0].Name(), "Die1Circuit");

    // Karst Fabric Module Submodule layout
    let karst_fabric = Cask2dLayout::FromUri("example://Karst/System/KarstModule", &opts).expect("layout karst fabric");
    let mut fabric_lines = 0;
    for cmd in karst_fabric.Commands() {
        if matches!(cmd, CaskRenderCommand::Line { .. }) {
            fabric_lines += 1;
        }
    }
    jeeves_assert!(ctx, fabric_lines >= 2, "Karst fabric must have wire lines");

    // Suite Folders: Karst and Rube open as folders listing their XplrExamples
    let karst_folder = Cask2dLayout::FromUri("example://Karst", &opts).expect("layout karst suite");
    jeeves_assert_eq!(ctx, karst_folder.Nodes()[0].Name(), "Karst");
    jeeves_assert!(ctx, karst_folder.FindNodeByName("System").is_some());

    let rube_suite = Cask2dLayout::FromUri("example://Rube", &opts).expect("layout rube suite");
    jeeves_assert_eq!(ctx, rube_suite.Nodes()[0].Name(), "Rube");
    jeeves_assert!(ctx, rube_suite.FindNodeByName("Adder8Example").is_some());
    jeeves_assert!(ctx,
                   rube_suite.FindNodeByName("DaddaMultiplier4x4").is_some());

    // Rube Submodule Navigation: HalfAdder HA1 (FullAdder submodule)
    let ha1_circuit = Cask2dLayout::FromUri("example://Rube/Adder8Example/Bit0/HA1", &opts).expect("layout ha1 submodule");
    jeeves_assert_eq!(ctx, ha1_circuit.Nodes()[0].Name(), "HA1");
    // HA1 root + 2 submodules (Xor, And) = 3 nodes
    jeeves_assert_eq!(ctx, ha1_circuit.NodeCount(), 3);
    let xor_mod = ha1_circuit.Nodes().iter().find(|n| n.Name() == "Xor");
    let and_mod = ha1_circuit.Nodes().iter().find(|n| n.Name() == "And");
    jeeves_assert!(ctx, xor_mod.is_some(), "HA1 must contain Xor submodule");
    jeeves_assert!(ctx, and_mod.is_some(), "HA1 must contain And submodule");

    // Rube Leaf Gate Navigation: XOR gate (HA1 submodule)
    let xor_circuit = Cask2dLayout::FromUri("example://Rube/Adder8Example/Bit0/HA1/Xor", &opts).expect("layout xor gate");
    jeeves_assert_eq!(ctx, xor_circuit.Nodes()[0].Name(), "Xor");
    jeeves_assert_eq!(ctx,
                      xor_circuit.NodeCount(),
                      2,
                      "Leaf XOR gate has canvas and component block");

    // Rube Adder8 Hierarchical Example
    let adder8 =
        Cask2dLayout::FromUri("example://Rube/Adder8Example", &opts).expect("layout adder8");
    jeeves_assert_eq!(ctx, adder8.Nodes()[0].Name(), "Adder8");
    // Adder8 root + 8 full adders Bit0..Bit7 = 9 nodes
    jeeves_assert_eq!(ctx, adder8.NodeCount(), 9, "Adder8 must have 8 submodules");

    // Rube Adder8 Submodule Bit0
    let bit0 =
        Cask2dLayout::FromUri("example://Rube/Adder8Example/Bit0", &opts).expect("layout bit0");
    jeeves_assert_eq!(ctx, bit0.Nodes()[0].Name(), "Bit0");
    jeeves_assert_eq!(ctx, bit0.NodeCount(), 4, "Bit0 must contain HA1, HA2, Or");

    // Karst Submodule Navigation: Host 0 directly under System
    let host0 =
        Cask2dLayout::FromUri("example://Karst/System/Host 0", &opts).expect("layout host0");
    jeeves_assert_eq!(ctx, host0.Nodes()[0].Name(), "Host 0");
    jeeves_assert_eq!(ctx, host0.NodeCount(), 2);

    // Karst Submodule Navigation: MemChan 0 under System with VPU 0
    let mc0 =
        Cask2dLayout::FromUri("example://Karst/System/MemChan 0", &opts).expect("layout memchan0");
    jeeves_assert_eq!(ctx, mc0.Nodes()[0].Name(), "MemChan 0");
    jeeves_assert_eq!(ctx, mc0.NodeCount(), 2);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, CircuitSchematicPinAndWireHitTesting, |ctx| {
    use crate::fenst::cask::Point;
    use crate::fenst::cask2d::{Cask2dLayout, Cask2dLayoutMode, Cask2dOptions};
    use crate::silo::USeg;

    let opts = Cask2dOptions::New().WithMode(Cask2dLayoutMode::CircuitSchematic);
    let full_adder = Cask2dLayout::FromUri("example://Rube/Adder8Example/Bit0", &opts)
        .expect("layout full-adder bit schematic");

    // Must have interactive pins and wire nets
    jeeves_assert!(ctx,
                   full_adder.PinCount() >= 6,
                   "FullAdder schematic must have interactive pins");
    jeeves_assert!(ctx,
                   full_adder.WireCount() >= 2,
                   "FullAdder schematic must have routed wire nets");

    let pins = full_adder.Pins();
    USeg::FromLen(pins.len() as u32).Traverse(|i| {
                                        let pin = &pins[i as usize];
                                        let hit = full_adder.FindPinAt(pin.Point());
                                        jeeves_assert!(ctx,
                                                       hit.is_some(),
                                                       "Exact pin contact point must hit-test");
                                        let hit_pin = hit.unwrap();
                                        jeeves_assert_eq!(ctx,
                                                          hit_pin.ModuleName(),
                                                          pin.ModuleName());
                                        jeeves_assert_eq!(ctx, hit_pin.PortName(), pin.PortName());
                                    });

    // Point outside any pin must return None
    let miss_pin = full_adder.FindPinAt(Point::New(9999.0, 9999.0));
    jeeves_assert!(ctx,
                   miss_pin.is_none(),
                   "Point outside schematic bounds must not hit pin");

    // Wire segment midpoint hit testing
    let wires = full_adder.Wires();
    USeg::FromLen(wires.len() as u32).Traverse(|i| {
                                         let wire = &wires[i as usize];
                                         jeeves_assert!(ctx,
                                                        !wire.Segments().is_empty(),
                                                        "Wire must contain line segments");
                                         let (p1, p2) = wire.Segments()[0];
                                         let mid =
                                             Point::New((p1.x + p2.x) * 0.5, (p1.y + p2.y) * 0.5);
                                         let hit = full_adder.FindWireAt(mid, 3.0);
                                         jeeves_assert!(ctx,
                                                        hit.is_some(),
                                                        "Wire segment midpoint must hit-test");
                                         jeeves_assert!(ctx,
                                                        !hit.unwrap().NetName().is_empty(),
                                                        "Hit wire must have non-empty NetName");
                                     });

    let miss_wire = full_adder.FindWireAt(Point::New(9999.0, 9999.0), 3.0);
    jeeves_assert!(ctx,
                   miss_wire.is_none(),
                   "Point outside schematic bounds must not hit wire");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(
             Fenst,
             CircuitSchematicConnectedPlacementAndPortSideLayout,
             |ctx| {
                 use crate::fenst::cask2d::{
                     Cask2dLayout, Cask2dLayoutMode, Cask2dOptions, PortSide,
                 };
                 use crate::silo::USeg;

                 let opts = Cask2dOptions::New().WithMode(Cask2dLayoutMode::CircuitSchematic);
                 let karst_system = Cask2dLayout::FromUri("example://Karst/System", &opts)
        .expect("layout Karst System schematic");

                 // 1. Module Placement & Ordering
                 let km = karst_system.FindNodeByName("KarstModule")
                                      .expect("KarstModule must exist");

                 // Hosts 0..7 must be ordered top-to-bottom on the West of KarstModule
                 let mut prev_host_y = 0.0f32;
                 USeg::FromLen(8).Traverse(|i| {
                     let name = format!("Host {}", i);
                     let host = karst_system.FindNodeByName(&name).expect("Host must exist");
                     jeeves_assert!(ctx,
                                    host.Bounds().x < km.Bounds().x,
                                    "Host must be to the West of KarstModule");
                     jeeves_assert!(ctx,
                                    host.Bounds().y > prev_host_y,
                                    "Hosts must be ordered monotonically top-to-bottom");
                     prev_host_y = host.Bounds().y;
                 });

                 // MemChans 0..7 must be ordered top-to-bottom on the East of KarstModule
                 let mut prev_mc_y = 0.0f32;
                 USeg::FromLen(8).Traverse(|i| {
                     let name = format!("MemChan {}", i);
                     let mc = karst_system.FindNodeByName(&name)
                                          .expect("MemChan must exist");
                     jeeves_assert!(ctx,
                                    mc.Bounds().x > km.Bounds().x,
                                    "MemChan must be to the East of KarstModule");
                     jeeves_assert!(ctx,
                                    mc.Bounds().y > prev_mc_y,
                                    "MemChans must be ordered monotonically top-to-bottom");
                     prev_mc_y = mc.Bounds().y;
                 });

                 // 2. Port Face (West vs East) Placement
                 let pins = karst_system.Pins();

                 // Hosts: both Req and Resp must face East towards KarstModule
                 USeg::FromLen(8).Traverse(|i| {
                     let host_name = format!("Host {}", i);
                     let req_pin =
                         pins.iter()
                             .find(|p| p.ModuleName() == host_name && p.PortName() == "Req");
                     let resp_pin =
                         pins.iter()
                             .find(|p| p.ModuleName() == host_name && p.PortName() == "Resp");
                     jeeves_assert!(ctx, req_pin.is_some(), "Host Req pin must exist");
                     jeeves_assert!(ctx, resp_pin.is_some(), "Host Resp pin must exist");
                     jeeves_assert_eq!(ctx,
                                       req_pin.unwrap().Side(),
                                       PortSide::East,
                                       "Host Req must face East towards KarstModule");
                     jeeves_assert_eq!(ctx,
                                       resp_pin.unwrap().Side(),
                                       PortSide::East,
                                       "Host Resp must face East towards KarstModule");
                 });

                 // MemChans: both Req and Resp must face West towards KarstModule
                 USeg::FromLen(8).Traverse(|i| {
                     let mc_name = format!("MemChan {}", i);
                     let req_pin =
                         pins.iter()
                             .find(|p| p.ModuleName() == mc_name && p.PortName() == "Req");
                     let resp_pin =
                         pins.iter()
                             .find(|p| p.ModuleName() == mc_name && p.PortName() == "Resp");
                     jeeves_assert!(ctx, req_pin.is_some(), "MemChan Req pin must exist");
                     jeeves_assert!(ctx, resp_pin.is_some(), "MemChan Resp pin must exist");
                     jeeves_assert_eq!(ctx,
                                       req_pin.unwrap().Side(),
                                       PortSide::West,
                                       "MemChan Req must face West towards KarstModule");
                     jeeves_assert_eq!(ctx,
                                       resp_pin.unwrap().Side(),
                                       PortSide::West,
                                       "MemChan Resp must face West towards KarstModule");
                 });

                 // KarstModule: Host ports and boundary inputs face West; MC ports and boundary outputs face East
                 USeg::FromLen(8).Traverse(|i| {
                                     let in_name = format!("Host_In_{}", i);
                                     let out_name = format!("Host_Out_{}", i);
                                     let in_pin = pins.iter().find(|p| {
                                                                 p.ModuleName() == "KarstModule"
                                                                 && p.PortName() == in_name
                                                             });
                                     let out_pin = pins.iter().find(|p| {
                                                                  p.ModuleName() == "KarstModule"
                                                                  && p.PortName() == out_name
                                                              });
                                     jeeves_assert!(ctx,
                                                    in_pin.is_some(),
                                                    "KarstModule Host_In must exist");
                                     jeeves_assert!(ctx,
                                                    out_pin.is_some(),
                                                    "KarstModule Host_Out must exist");
                                     jeeves_assert_eq!(ctx,
                                                       in_pin.unwrap().Side(),
                                                       PortSide::West,
                                                       "Host_In must face West towards Hosts");
                                     jeeves_assert_eq!(ctx,
                                                       out_pin.unwrap().Side(),
                                                       PortSide::West,
                                                       "Host_Out must face West towards Hosts");

                                     let mc_in_name = format!("MC_In_{}", i);
                                     let mc_out_name = format!("MC_Out_{}", i);
                                     let mc_in_pin = pins.iter().find(|p| {
                                                                    p.ModuleName() == "KarstModule"
                                                                    && p.PortName() == mc_in_name
                                                                });
                                     let mc_out_pin = pins.iter().find(|p| {
                                                                     p.ModuleName() == "KarstModule"
                                                                     && p.PortName() == mc_out_name
                                                                 });
                                     jeeves_assert!(ctx,
                                                    mc_in_pin.is_some(),
                                                    "KarstModule MC_In must exist");
                                     jeeves_assert!(ctx,
                                                    mc_out_pin.is_some(),
                                                    "KarstModule MC_Out must exist");
                                     jeeves_assert_eq!(ctx,
                                                       mc_in_pin.unwrap().Side(),
                                                       PortSide::East,
                                                       "MC_In must face East towards MemChans");
                                     jeeves_assert_eq!(ctx,
                                                       mc_out_pin.unwrap().Side(),
                                                       PortSide::East,
                                                       "MC_Out must face East towards MemChans");
                                 });

                 // 3. Direct Channel Manhattan Wire Routing (3 segments each)
                 let wires = karst_system.Wires();
                 USeg::FromLen(wires.len() as u32).Traverse(|i| {
                     let w = &wires[i as usize];
                     if (w.DriverModule().starts_with("Host ") && w.SinkModule() == "KarstModule")
                        || (w.DriverModule() == "KarstModule"
                            && w.SinkModule().starts_with("Host "))
                     {
                         jeeves_assert_eq!(ctx,
                                           w.Segments().len(),
                                           3,
                                           "Inter-column wire must route directly with 3 segments");
                     }
                     if (w.DriverModule() == "KarstModule"
                         && w.SinkModule().starts_with("MemChan "))
                        || (w.DriverModule().starts_with("MemChan ")
                            && w.SinkModule() == "KarstModule")
                     {
                         jeeves_assert_eq!(ctx,
                                           w.Segments().len(),
                                           3,
                                           "Inter-column wire must route directly with 3 segments");
                     }
                 });
             }
);

//-------------------------------------------------------------------------------------------------

jeeves_test!(
             Fenst,
             CircuitSchematicSubmoduleExplorationPortPlacementInvariance,
             |ctx| {
                 use crate::fenst::cask2d::{
                     Cask2dLayout, Cask2dLayoutMode, Cask2dOptions, PortSide,
                 };
                 use crate::silo::USeg;

                 let opts = Cask2dOptions::New().WithMode(Cask2dLayoutMode::CircuitSchematic);

                 // 1. Exploring leaf submodule Host 0 directly via URI:
                 // In Karst/System parent, Host 0 was placed on West of KarstModule, with Req and Resp on East face.
                 // When explored directly, both Req and Resp must remain on East face!
                 let host0_layout = Cask2dLayout::FromUri("example://Karst/System/Host 0", &opts)
        .expect("layout Host 0 submodule schematic");
                 let host0_pins = host0_layout.Pins();

                 let req_pin = host0_pins.iter()
                                         .find(|p| p.PortName() == "Req")
                                         .expect("Req pin exists");
                 let resp_pin = host0_pins.iter()
                                          .find(|p| p.PortName() == "Resp")
                                          .expect("Resp pin exists");
                 jeeves_assert_eq!(ctx,
                                   req_pin.Side(),
                                   PortSide::East,
                                   "Explored Host 0: Req must remain on East face as decided in parent");
                 jeeves_assert_eq!(ctx,
                                   resp_pin.Side(),
                                   PortSide::East,
                                   "Explored Host 0: Resp must remain on East face as decided in parent");

                 // 2. Exploring leaf submodule MemChan 0 directly via URI:
                 // In Karst/System parent, MemChan 0 was placed on East of KarstModule, with Req and Resp on West face.
                 // When explored directly, both Req and Resp must remain on West face!
                 let mc0_layout = Cask2dLayout::FromUri("example://Karst/System/MemChan 0", &opts)
        .expect("layout MemChan 0 submodule schematic");
                 let mc0_pins = mc0_layout.Pins();

                 let mc_req_pin = mc0_pins.iter()
                                          .find(|p| p.PortName() == "Req")
                                          .expect("Req pin exists");
                 let mc_resp_pin = mc0_pins.iter()
                                           .find(|p| p.PortName() == "Resp")
                                           .expect("Resp pin exists");
                 jeeves_assert_eq!(ctx,
                                   mc_req_pin.Side(),
                                   PortSide::West,
                                   "Explored MemChan 0: Req must remain on West face as decided in parent");
                 jeeves_assert_eq!(ctx,
                                   mc_resp_pin.Side(),
                                   PortSide::West,
                                   "Explored MemChan 0: Resp must remain on West face as decided in parent");

                 // 3. Exploring container submodule KarstModule directly via URI:
                 // In Karst/System parent, KarstModule had Host ports on West and MC ports on East.
                 // When explored directly as a container, its boundary ports on the outer canvas frame must retain:
                 // - Host_In_0..7 and Host_Out_0..7 on West boundary
                 // - MC_In_0..7 and MC_Out_0..7 on East boundary
                 let km_layout = Cask2dLayout::FromUri("example://Karst/System/KarstModule", &opts)
        .expect("layout KarstModule submodule schematic");
                 let km_pins = km_layout.Pins();

                 USeg::FromLen(8).Traverse(|i| {
        let in_name = format!("Host_In_{}", i);
        let out_name = format!("Host_Out_{}", i);
        let in_pin = km_pins.iter().find(|p| p.PortName() == in_name).expect("Host_In exists");
        let out_pin = km_pins.iter().find(|p| p.PortName() == out_name).expect("Host_Out exists");
        jeeves_assert_eq!(ctx, in_pin.Side(), PortSide::West, "Explored KarstModule: Host_In must remain on West boundary");
        jeeves_assert_eq!(ctx, out_pin.Side(), PortSide::West, "Explored KarstModule: Host_Out must remain on West boundary");

        let mc_in_name = format!("MC_In_{}", i);
        let mc_out_name = format!("MC_Out_{}", i);
        let mc_in_pin = km_pins.iter().find(|p| p.PortName() == mc_in_name).expect("MC_In exists");
        let mc_out_pin = km_pins.iter().find(|p| p.PortName() == mc_out_name).expect("MC_Out exists");
        jeeves_assert_eq!(ctx, mc_in_pin.Side(), PortSide::East, "Explored KarstModule: MC_In must remain on East boundary");
        jeeves_assert_eq!(ctx, mc_out_pin.Side(), PortSide::East, "Explored KarstModule: MC_Out must remain on East boundary");
    });

                 let clk_pin = km_pins.iter()
                                      .find(|p| p.PortName() == "SysClk")
                                      .expect("SysClk exists");
                 let rst_pin = km_pins.iter()
                                      .find(|p| p.PortName() == "Reset_n")
                                      .expect("Reset_n exists");
                 let status_pin = km_pins.iter()
                                         .find(|p| p.PortName() == "Status")
                                         .expect("Status exists");
                 let int_pin = km_pins.iter()
                                      .find(|p| p.PortName() == "Interrupt")
                                      .expect("Interrupt exists");
                 jeeves_assert_eq!(ctx,
                                   clk_pin.Side(),
                                   PortSide::West,
                                   "Explored KarstModule: SysClk on West boundary");
                 jeeves_assert_eq!(ctx,
                                   rst_pin.Side(),
                                   PortSide::West,
                                   "Explored KarstModule: Reset_n on West boundary");
                 jeeves_assert_eq!(ctx,
                                   status_pin.Side(),
                                   PortSide::East,
                                   "Explored KarstModule: Status on East boundary");
                 jeeves_assert_eq!(ctx,
                                   int_pin.Side(),
                                   PortSide::East,
                                   "Explored KarstModule: Interrupt on East boundary");
             }
);

//-------------------------------------------------------------------------------------------------
// Planar Sketch Document, Entities, and Bounds Tests
jeeves_test!(Fenst, SketchDocumentPrimitiveCreationAndBounds, |ctx| {
    use crate::fenst::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    jeeves_assert_eq!(ctx, doc.EntityCount(), 0);
    jeeves_assert_eq!(ctx, doc.Revision(), 0);

    // 1. Line addition
    let l_id = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 50.0))
                  .expect("valid line");
    jeeves_assert_eq!(ctx, l_id, 1);
    jeeves_assert_eq!(ctx, doc.EntityCount(), 1);

    // 2. Circle addition
    let c_id = doc.AddCircle(SketchPoint::New(50.0, 50.0), 25.0)
                  .expect("valid circle");
    jeeves_assert_eq!(ctx, c_id, 2);

    // 3. Arc addition
    let a_id = doc.AddArc(SketchPoint::New(0.0, 0.0), 10.0, 0.0, std::f64::consts::PI)
                  .expect("valid arc");
    jeeves_assert_eq!(ctx, a_id, 3);

    // 4. Ellipse addition
    let e_id = doc.AddEllipse(SketchPoint::New(200.0, 100.0), 40.0, 20.0, 0.0)
                  .expect("valid ellipse");
    jeeves_assert_eq!(ctx, e_id, 4);

    // 5. Polyline addition
    let pts = [SketchPoint::New(0.0, 0.0),
               SketchPoint::New(20.0, 0.0),
               SketchPoint::New(10.0, 15.0)];
    let p_id = doc.AddPolyline((&pts).into(), true)
                  .expect("valid polyline");
    jeeves_assert_eq!(ctx, p_id, 5);
    jeeves_assert_eq!(ctx, doc.EntityCount(), 5);

    // Verify overall bounds
    let bounds = doc.ComputeBounds();
    jeeves_assert!(ctx, bounds.IsValid());
    jeeves_assert!(ctx, bounds._Min._X <= -10.0);
    jeeves_assert!(ctx, bounds._Max._X >= 240.0);

    // Verify parameter rejection
    jeeves_assert!(ctx, doc.AddCircle(SketchPoint::New(0.0, 0.0), 0.0).is_err());
    jeeves_assert!(ctx,
                   doc.AddCircle(SketchPoint::New(0.0, 0.0), -5.0).is_err());
    jeeves_assert!(ctx,
                   doc.AddLine(SketchPoint::New(10.0, 10.0), SketchPoint::New(10.0, 10.0))
                      .is_err());
    jeeves_assert!(ctx,
                   doc.AddArc(SketchPoint::New(0.0, 0.0), 10.0, 0.0, 0.0)
                      .is_err());
    jeeves_assert!(ctx,
                   doc.AddArc(SketchPoint::New(0.0, 0.0),
                              10.0,
                              0.0,
                              3.0 * std::f64::consts::PI)
                      .is_err());
});

//-------------------------------------------------------------------------------------------------
// Entity Removal and Slot Reindexing
jeeves_test!(Fenst, SketchDocumentEntityRemovalAndSlotReindexing, |ctx| {
    use crate::fenst::sketch::{SketchDocument, SketchPoint};

    let mut doc = SketchDocument::New();
    let id1 = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(10.0, 0.0))
                 .unwrap();
    let id2 = doc.AddLine(SketchPoint::New(10.0, 0.0), SketchPoint::New(20.0, 0.0))
                 .unwrap();
    let id3 = doc.AddLine(SketchPoint::New(20.0, 0.0), SketchPoint::New(30.0, 0.0))
                 .unwrap();

    jeeves_assert_eq!(ctx, doc.EntityCount(), 3);
    jeeves_assert!(ctx, doc.FindEntity(id2).is_some());

    // Remove middle entity
    let removed = doc.RemoveEntity(id2).expect("remove id2");
    jeeves_assert_eq!(ctx, removed.Id(), id2);
    jeeves_assert_eq!(ctx, doc.EntityCount(), 2);

    // Binary search lookup should succeed for id1 and id3, and return None for id2
    jeeves_assert!(ctx, doc.FindEntity(id1).is_some());
    jeeves_assert!(ctx, doc.FindEntity(id2).is_none());
    jeeves_assert!(ctx, doc.FindEntity(id3).is_some());
});

//-------------------------------------------------------------------------------------------------
// Sketch History Transactional Undo/Redo & Dirty Tracking
jeeves_test!(
             Fenst,
             SketchHistoryTransactionalUndoRedoAndDirtyTracking,
             |ctx| {
                 use crate::fenst::sketch::{
                     LineSegment, SketchDocument, SketchEntity, SketchPoint, SketchPrimitive,
                 };
                 use crate::fenst::sketch_edit::{SketchHistory, SketchPatchBuilder};

                 let mut doc = SketchDocument::New();
                 let mut history = SketchHistory::New(32);
                 jeeves_assert!(ctx, !history.CanUndo());
                 jeeves_assert!(ctx, !history.CanRedo());
                 jeeves_assert!(ctx, !history.IsDirty(doc.Revision()));

                 // Construct a patch with an added line
                 let line_ent = SketchEntity::New(
        100,
        SketchPrimitive::Line(LineSegment::New(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 50.0))),
    );
                 let mut builder = SketchPatchBuilder::New();
                 builder.AddEntity(line_ent);
                 let patch = builder.Build();

                 // Commit patch
                 let _change_set = history.CommitPatch(&mut doc, patch).expect("commit patch");
                 jeeves_assert_eq!(ctx, doc.EntityCount(), 1);
                 jeeves_assert!(ctx, history.CanUndo());
                 jeeves_assert!(ctx, !history.CanRedo());
                 jeeves_assert!(ctx, history.IsDirty(doc.Revision()));

                 // Mark as saved
                 history.MarkSaved(doc.Revision());
                 jeeves_assert!(ctx, !history.IsDirty(doc.Revision()));

                 // Undo
                 let _undo_cs = history.Undo(&mut doc)
                                       .expect("undo")
                                       .expect("some change set");
                 jeeves_assert_eq!(ctx, doc.EntityCount(), 0);
                 jeeves_assert!(ctx, !history.CanUndo());
                 jeeves_assert!(ctx, history.CanRedo());
                 jeeves_assert!(ctx, history.IsDirty(doc.Revision()));

                 // Redo
                 let _redo_cs = history.Redo(&mut doc)
                                       .expect("redo")
                                       .expect("some change set");
                 jeeves_assert_eq!(ctx, doc.EntityCount(), 1);
                 jeeves_assert!(ctx, history.CanUndo());
                 jeeves_assert!(ctx, !history.CanRedo());
             }
);

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, SketchXplrHierarchyAndLeafInspection, |ctx| {
    use crate::fenst::sketch::{SketchDocument, SketchPoint};
    use crate::fenst::sketch_xplr::SketchXplr;
    use crate::fenst::xplr::Xplr;

    let mut doc = SketchDocument::New();
    let p1 = SketchPoint::New(0.0, 0.0);
    let p2 = SketchPoint::New(100.0, 0.0);
    let id1 = doc.AddLine(p1, p2).expect("add line");
    let id2 = doc.AddCircle(SketchPoint::New(50.0, 50.0), 25.0)
                 .expect("add circle");

    let xplr = SketchXplr::FromDocument(&doc, "TestSketch", "example://sketch/test");
    jeeves_assert_eq!(ctx, xplr.Name(), "TestSketch");
    jeeves_assert_eq!(ctx, xplr.Path(), "example://sketch/test");
    jeeves_assert!(ctx, !xplr.IsLeaf());

    let branch = xplr.Branch().expect("branch");
    let children = branch.Children().expect("children");
    jeeves_assert_eq!(ctx, children.Len(), 3);

    // Verify 3 top-level branches: Layers, Groups, Entities
    let layers_child = children.Arr().Get(0).unwrap();
    let groups_child = children.Arr().Get(1).unwrap();
    let entities_child = children.Arr().Get(2).unwrap();

    jeeves_assert_eq!(ctx, layers_child.Name(), "Layers");
    jeeves_assert_eq!(ctx, groups_child.Name(), "Groups");
    jeeves_assert_eq!(ctx, entities_child.Name(), "Entities");

    // Inspect entities branch
    let ent_branch = entities_child.Branch().expect("entities branch");
    let ent_children = ent_branch.Children().expect("entity children");
    jeeves_assert_eq!(ctx, ent_children.Len(), 2);

    let ent1 = ent_children.Arr().Get(0).unwrap();
    let ent2 = ent_children.Arr().Get(1).unwrap();
    jeeves_assert!(ctx, ent1.IsLeaf());
    jeeves_assert!(ctx, ent2.IsLeaf());
    jeeves_assert!(ctx, ent1.Name().contains(&format!("Line {}", id1)));
    jeeves_assert!(ctx, ent2.Name().contains(&format!("Circle {}", id2)));
});

//-------------------------------------------------------------------------------------------------
// 2D Corner Fillet & Chamfer Geometry Engine and Reversible Patch
jeeves_test!(Fenst, SketchFilletAndChamferCalculations, |ctx| {
    use crate::fenst::sketch::{LineSegment, SketchDocument, SketchPoint, SketchPrimitive};
    use crate::fenst::sketch_edit::SketchHistory;
    use crate::fenst::sketch_fillet::SketchFillet;

    // Corner at origin (0, 0): Line 1 goes (0, 50) -> (0, 0), Line 2 goes (0, 0) -> (50, 0)
    let l1 = LineSegment::New(SketchPoint::New(0.0, 50.0), SketchPoint::New(0.0, 0.0));
    let l2 = LineSegment::New(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 0.0));

    // 1. Fillet calculation
    let fillet_res = SketchFillet::ComputeFillet(&l1, &l2, 10.0).expect("compute fillet");
    jeeves_assert!(ctx, (fillet_res.tangent1._X - 0.0).abs() < 1e-4);
    jeeves_assert!(ctx, (fillet_res.tangent1._Y - 10.0).abs() < 1e-4);
    jeeves_assert!(ctx, (fillet_res.tangent2._X - 10.0).abs() < 1e-4);
    jeeves_assert!(ctx, (fillet_res.tangent2._Y - 0.0).abs() < 1e-4);
    jeeves_assert!(ctx, (fillet_res.center._X - 10.0).abs() < 1e-4);
    jeeves_assert!(ctx, (fillet_res.center._Y - 10.0).abs() < 1e-4);
    jeeves_assert!(ctx, (fillet_res.arc._Radius - 10.0).abs() < 1e-4);

    // 2. Chamfer calculation
    let chamfer_res = SketchFillet::ComputeChamfer(&l1, &l2, 12.0, 12.0).expect("compute chamfer");
    jeeves_assert!(ctx, (chamfer_res.cut1._X - 0.0).abs() < 1e-4);
    jeeves_assert!(ctx, (chamfer_res.cut1._Y - 12.0).abs() < 1e-4);
    jeeves_assert!(ctx, (chamfer_res.cut2._X - 12.0).abs() < 1e-4);
    jeeves_assert!(ctx, (chamfer_res.cut2._Y - 0.0).abs() < 1e-4);

    // 3. Document patch and undo/redo
    let mut doc = SketchDocument::New();
    let id1 = doc.AddLine(SketchPoint::New(0.0, 50.0), SketchPoint::New(0.0, 0.0)).unwrap();
    let id2 = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 0.0)).unwrap();
    let mut history = SketchHistory::New(50);

    let patch = SketchFillet::BuildFilletPatch(&doc, id1, id2, 10.0).expect("build fillet patch");
    let _ = history.CommitPatch(&mut doc, patch).expect("commit patch");

    // Entity count is now 3 (trimmed l1, trimmed l2, and the fillet arc)
    jeeves_assert_eq!(ctx, doc.EntityCount(), 3);
    jeeves_assert!(ctx, history.CanUndo());

    // Undo restores original 2 lines
    let _ = history.Undo(&mut doc).expect("undo").expect("undo cs");
    jeeves_assert_eq!(ctx, doc.EntityCount(), 2);
    if let Some(ent) = doc.FindEntity(id1) && let SketchPrimitive::Line(l) = ent.Primitive() {
        jeeves_assert_eq!(ctx, l._End, SketchPoint::New(0.0, 0.0));
    }

    // 4. Metadata inheritance on connector (F06)
    let mut doc_meta = SketchDocument::New();
    let l_c1 = doc_meta.AddLine(SketchPoint::New(0.0, 40.0), SketchPoint::New(0.0, 0.0)).unwrap();
    let l_c2 = doc_meta.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(40.0, 0.0)).unwrap();
    let e1 = doc_meta.FindEntityMut(l_c1).unwrap();
    *e1 = e1.clone().WithConstruction(true);
    let e2 = doc_meta.FindEntityMut(l_c2).unwrap();
    *e2 = e2.clone().WithConstruction(true);
    let patch_meta = SketchFillet::BuildFilletPatch(&doc_meta, l_c1, l_c2, 8.0).expect("build meta fillet");
    jeeves_assert_eq!(ctx, patch_meta.Added().Len(), 1);
    jeeves_assert!(ctx, patch_meta.Added().Get(0).unwrap().IsConstruction());
});

//-------------------------------------------------------------------------------------------------
// Engineering Dimensions Model, Calculations, and Standards-compliant Callout Formatting
jeeves_test!(Fenst, SketchDimensionFormulasAndFormatting, |ctx| {
    use crate::fenst::sketch::SketchPoint;
    use crate::fenst::sketch_dimension::{DimensionKind, SketchDimension};

    let p1 = SketchPoint::New(10.0, 20.0);
    let p2 = SketchPoint::New(70.0, 100.0);

    // 1. Linear aligned (60^2 + 80^2 = 100^2)
    let dim_aligned = SketchDimension::New(1, DimensionKind::LinearAligned, p1, p2, 15.0, u32::MAX);
    jeeves_assert!(ctx, (dim_aligned.Value() - 100.0).abs() < 1e-6);
    jeeves_assert_eq!(ctx, dim_aligned.FormattedText("mm"), "100.00 mm");

    let (ext1, ext2) = dim_aligned.ExtensionLines();
    jeeves_assert!(ctx, (ext1.0._X - p1._X).abs() < 1e-6);
    jeeves_assert!(ctx, (ext2.0._X - p2._X).abs() < 1e-6);

    let (arrow1, arrow2) = dim_aligned.Arrowheads(4.0);
    jeeves_assert_eq!(ctx, arrow1.len(), 3);
    jeeves_assert_eq!(ctx, arrow2.len(), 3);

    // 2. Linear horizontal and vertical
    let dim_h = SketchDimension::New(2, DimensionKind::LinearHorizontal, p1, p2, 10.0, u32::MAX);
    jeeves_assert!(ctx, (dim_h.Value() - 60.0).abs() < 1e-6);
    jeeves_assert_eq!(ctx, dim_h.FormattedText("mm"), "60.00 mm");

    let dim_v = SketchDimension::New(3, DimensionKind::LinearVertical, p1, p2, 10.0, u32::MAX);
    jeeves_assert!(ctx, (dim_v.Value() - 80.0).abs() < 1e-6);
    jeeves_assert_eq!(ctx, dim_v.FormattedText("mm"), "80.00 mm");

    // 3. Radial and Diametral
    let center = SketchPoint::New(0.0, 0.0);
    let rim = SketchPoint::New(25.0, 0.0);
    let dim_r = SketchDimension::New(4, DimensionKind::Radial, center, rim, 0.0, u32::MAX);
    jeeves_assert!(ctx, (dim_r.Value() - 25.0).abs() < 1e-6);
    jeeves_assert_eq!(ctx, dim_r.FormattedText("mm"), "R25.00 mm");

    let dim_d = SketchDimension::New(5, DimensionKind::Diametral, center, rim, 0.0, u32::MAX);
    jeeves_assert!(ctx, (dim_d.Value() - 50.0).abs() < 1e-6);
    jeeves_assert_eq!(ctx, dim_d.FormattedText("mm"), "⌀50.00 mm");

    // 4. Angular
    let dim_ang = SketchDimension::New(6, DimensionKind::Angular, SketchPoint::New(10.0, 0.0), SketchPoint::New(0.0, 10.0), 20.0, u32::MAX);
    jeeves_assert!(ctx, (dim_ang.Value() - 90.0).abs() < 1e-4);
    jeeves_assert_eq!(ctx, dim_ang.FormattedText("mm"), "90.0°");
});

//-------------------------------------------------------------------------------------------------
// Transactional Dimension Edits, History Undo/Redo, and Target Entity Consistency
jeeves_test!(Fenst, SketchDimensionTransactionalHistoryAndTargetSync, |ctx| {
    use crate::fenst::sketch::{LineSegment, SketchDocument, SketchPoint, SketchPrimitive};
    use crate::fenst::sketch_dimension::{DimensionKind, SketchDimension};
    use crate::fenst::sketch_edit::{SketchHistory, SketchPatch, SketchPatchBuilder};

    let mut doc = SketchDocument::New();
    let id1 = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(100.0, 0.0)).unwrap();
    let mut history = SketchHistory::New(50);
    history.MarkSaved(doc.Revision());
    jeeves_assert!(ctx, !history.IsDirty(doc.Revision()));

    // 1. Transactional dimension creation (F02)
    let dim = SketchDimension::New(
        1,
        DimensionKind::LinearAligned,
        SketchPoint::New(0.0, 0.0),
        SketchPoint::New(100.0, 0.0),
        15.0,
        id1,
    );
    let patch = SketchPatch::DimensionAdd(dim);
    let _ = history.CommitPatch(&mut doc, patch).expect("commit dim patch");

    jeeves_assert_eq!(ctx, doc.DimensionCount(), 1);
    jeeves_assert!(ctx, history.CanUndo());
    jeeves_assert!(ctx, history.IsDirty(doc.Revision()));

    // 2. Undo dimension creation (F02)
    let _ = history.Undo(&mut doc).expect("undo").expect("undo cs");
    jeeves_assert_eq!(ctx, doc.DimensionCount(), 0);
    jeeves_assert!(ctx, !history.IsDirty(doc.Revision()));

    // 3. Redo dimension creation (F02, F05)
    let _ = history.Redo(&mut doc).expect("redo").expect("redo cs");
    jeeves_assert_eq!(ctx, doc.DimensionCount(), 1);
    jeeves_assert_eq!(ctx, doc.FindDimension(1).unwrap()._Id, 1);

    // 4. Linked dimension synchronizes when target entity is modified (F04)
    let old_ent = doc.FindEntity(id1).cloned().unwrap();
    let mut new_ent = old_ent.clone();
    new_ent.SetPrimitive(SketchPrimitive::Line(LineSegment::New(
        SketchPoint::New(0.0, 0.0),
        SketchPoint::New(200.0, 0.0),
    )));
    let mut builder = SketchPatchBuilder::New();
    builder.ReplaceEntity(old_ent, new_ent);
    let _ = history.CommitPatch(&mut doc, builder.Build()).expect("commit line resize");

    let synced_dim = doc.FindDimension(1).expect("find synced dim");
    jeeves_assert!(ctx, (synced_dim.Value() - 200.0).abs() < 1e-6);

    // 5. Deleting target entity removes linked dimension (F04, R01)
    let ent_to_del = doc.FindEntity(id1).cloned().unwrap();
    let mut del_builder = SketchPatchBuilder::New();
    del_builder.RemoveEntity(ent_to_del);
    let _ = history.CommitPatch(&mut doc, del_builder.Build()).expect("commit line delete");
    jeeves_assert_eq!(ctx, doc.DimensionCount(), 0);

    // 6. R01: Undoing target deletion restores linked dimension with original ID and attachment!
    let _ = history.Undo(&mut doc).expect("undo delete").expect("undo cs");
    jeeves_assert_eq!(ctx, doc.EntityCount(), 1);
    jeeves_assert_eq!(ctx, doc.DimensionCount(), 1);
    let restored_dim = doc.FindDimension(1).expect("find restored dim");
    jeeves_assert_eq!(ctx, restored_dim._TargetEntityId, id1);
    jeeves_assert!(ctx, (restored_dim.Value() - 200.0).abs() < 1e-6);

    // 7. R01: Redoing target deletion re-removes both entity and linked dimension
    let _ = history.Redo(&mut doc).expect("redo delete").expect("redo cs");
    jeeves_assert_eq!(ctx, doc.EntityCount(), 0);
    jeeves_assert_eq!(ctx, doc.DimensionCount(), 0);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, SketchTransactionalWorkplaneAndLayerHistory, |ctx| {
    use crate::fenst::sketch::{SketchDocument, SketchPlane};
    use crate::fenst::sketch_edit::{SketchHistory, SketchPatch};

    let mut doc = SketchDocument::New();
    let mut history = SketchHistory::New(50);
    history.MarkSaved(doc.Revision());

    // 1. Transactional workplane change (R02)
    let old_plane = *doc.Plane();
    let new_plane = SketchPlane::Xz();
    let plane_patch = SketchPatch::PlaneChangePatch(old_plane, new_plane);
    let _ = history.CommitPatch(&mut doc, plane_patch).expect("commit plane");
    jeeves_assert_eq!(ctx, *doc.Plane(), new_plane);
    jeeves_assert!(ctx, history.IsDirty(doc.Revision()));

    // 2. Transactional layer modification (R02)
    let old_layer = doc.FindLayer(0).cloned().unwrap();
    let mut new_layer = old_layer.clone();
    new_layer.SetVisible(false);
    let layer_patch = SketchPatch::LayerChangePatch(old_layer, new_layer);
    let _ = history.CommitPatch(&mut doc, layer_patch).expect("commit layer");
    jeeves_assert!(ctx, !doc.FindLayer(0).unwrap().IsVisible());

    // 3. Undo layer modification
    let _ = history.Undo(&mut doc).expect("undo layer").expect("cs");
    jeeves_assert!(ctx, doc.FindLayer(0).unwrap().IsVisible());

    // 4. Undo workplane change -> returns to saved revision and clean state!
    let _ = history.Undo(&mut doc).expect("undo plane").expect("cs");
    jeeves_assert_eq!(ctx, *doc.Plane(), old_plane);
    jeeves_assert!(ctx, !history.IsDirty(doc.Revision()));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, SketchDimensionRadialDirectionAndTextPosSync, |ctx| {
    use crate::fenst::sketch::{Circle, SketchDocument, SketchPoint, SketchPrimitive};
    use crate::fenst::sketch_dimension::{DimensionKind, SketchDimension};
    use crate::fenst::sketch_edit::{SketchHistory, SketchPatch, SketchPatchBuilder};

    let mut doc = SketchDocument::New();
    let c_id = doc.AddCircle(SketchPoint::New(50.0, 50.0), 25.0).unwrap();
    let mut history = SketchHistory::New(50);

    // Callout ray pointing at 45 degrees
    let angle = std::f64::consts::FRAC_PI_4;
    let p2 = SketchPoint::New(50.0 + 25.0 * angle.cos(), 50.0 + 25.0 * angle.sin());
    let dim = SketchDimension::New(1, DimensionKind::Radial, SketchPoint::New(50.0, 50.0), p2, 0.0, c_id);
    let _ = history.CommitPatch(&mut doc, SketchPatch::DimensionAdd(dim)).unwrap();

    // Replace circle: move center to (100, 100), expand radius to 40
    let old_c = doc.FindEntity(c_id).cloned().unwrap();
    let mut new_c = old_c.clone();
    new_c.SetPrimitive(SketchPrimitive::Circle(Circle::New(SketchPoint::New(100.0, 100.0), 40.0)));
    let mut builder = SketchPatchBuilder::New();
    builder.ReplaceEntity(old_c, new_c);
    let _ = history.CommitPatch(&mut doc, builder.Build()).unwrap();

    // R03: Direction angle is preserved at PI/4, text pos updated
    let updated = doc.FindDimension(1).unwrap();
    jeeves_assert!(ctx, (updated._P1._X - 100.0).abs() < 1e-4);
    jeeves_assert!(ctx, (updated._P1._Y - 100.0).abs() < 1e-4);
    let exp_p2_x = 100.0 + 40.0 * angle.cos();
    let exp_p2_y = 100.0 + 40.0 * angle.sin();
    jeeves_assert!(ctx, (updated._P2._X - exp_p2_x).abs() < 1e-4);
    jeeves_assert!(ctx, (updated._P2._Y - exp_p2_y).abs() < 1e-4);

    // Undo reverts to original
    let _ = history.Undo(&mut doc).unwrap();
    let reverted = doc.FindDimension(1).unwrap();
    jeeves_assert!(ctx, (reverted._P1._X - 50.0).abs() < 1e-4);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, SketchGroupedFilletAndChamferMembershipSync, |ctx| {
    use crate::fenst::sketch::{SketchDocument, SketchGroup, SketchPoint};
    use crate::fenst::sketch_edit::SketchHistory;
    use crate::fenst::sketch_fillet::SketchFillet;
    use crate::silo::{IArr, Stash};

    let mut doc = SketchDocument::New();
    let l1 = doc.AddLine(SketchPoint::New(0.0, 50.0), SketchPoint::New(0.0, 0.0)).unwrap();
    let l2 = doc.AddLine(SketchPoint::New(0.0, 0.0), SketchPoint::New(50.0, 0.0)).unwrap();

    let mut members = Stash::New();
    members.Push(l1);
    members.Push(l2);
    let group = SketchGroup::New(10, "Group10", members.IntoBuff());

    // Assign group to entities
    let e1 = doc.FindEntity(l1).cloned().unwrap().WithGroup(10);
    *doc.FindEntityMut(l1).unwrap() = e1;
    let e2 = doc.FindEntity(l2).cloned().unwrap().WithGroup(10);
    *doc.FindEntityMut(l2).unwrap() = e2;

    let mut groups = Stash::New();
    groups.Push(group);
    let plane = *doc.Plane();
    let layers = crate::silo::Buff::FromDispenser(doc.Layers().Size(), |i| doc.Layers()[i].clone());
    doc.RestoreSettings("mm", plane, layers.Arr(), groups.Arr(), 1).unwrap();

    // R04: Build fillet patch for grouped lines
    let patch = SketchFillet::BuildFilletPatch(&doc, l1, l2, 10.0).unwrap();
    let mut history = SketchHistory::New(50);
    let _ = history.CommitPatch(&mut doc, patch).unwrap();

    // Verify arc entity has group 10 and group 10 member list contains arc
    let mut arc_id = 0;
    doc.Entities().Traverse(|e| {
        if let crate::fenst::sketch::SketchPrimitive::Arc(_) = e.Primitive() {
            arc_id = e.Id();
        }
    });
    jeeves_assert!(ctx, arc_id > 0);
    jeeves_assert_eq!(ctx, doc.FindEntity(arc_id).unwrap().GroupId(), 10);
    let g10 = doc.FindGroup(10).unwrap();
    let mut found_arc = false;
    g10.MemberIds().Traverse(|m| found_arc |= *m == arc_id);
    jeeves_assert!(ctx, found_arc);

    // Verify document passes integrity validation
    let layers2 = crate::silo::Buff::FromDispenser(doc.Layers().Size(), |i| doc.Layers()[i].clone());
    let groups2 = crate::silo::Buff::FromDispenser(doc.Groups().Size(), |i| doc.Groups()[i].clone());
    let validation = doc.RestoreSettings("mm", plane, layers2.Arr(), groups2.Arr(), 2);
    jeeves_assert!(ctx, validation.is_ok());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, SketchDocumentMonotonicAppendAndLinearRemoval, |ctx| {
    use crate::fenst::sketch::{LineSegment, SketchDocument, SketchEntity, SketchPoint, SketchPrimitive};

    let mut doc = SketchDocument::New();
    let count = 5_000u32;
    let mut i = 1u32;
    while i <= count {
        let p1 = SketchPoint::New(i as f64, 0.0);
        let p2 = SketchPoint::New(i as f64, 10.0);
        let entity = SketchEntity::New(i, SketchPrimitive::Line(LineSegment::New(p1, p2)));
        let inserted_id = doc.AppendEntity(entity);
        jeeves_assert_eq!(ctx, inserted_id, i);
        i += 1;
    }
    jeeves_assert_eq!(ctx, doc.EntityCount(), count);

    // Verify binary search lookup works for all
    jeeves_assert!(ctx, doc.FindEntity(1).is_some());
    jeeves_assert!(ctx, doc.FindEntity(2500).is_some());
    jeeves_assert!(ctx, doc.FindEntity(count).is_some());

    // Linear removal of middle element (2500)
    let removed_mid = doc.RemoveEntity(2500);
    jeeves_assert!(ctx, removed_mid.is_ok());
    jeeves_assert_eq!(ctx, doc.EntityCount(), count - 1);
    jeeves_assert!(ctx, doc.FindEntity(2500).is_none());
    jeeves_assert!(ctx, doc.FindEntity(2499).is_some());
    jeeves_assert!(ctx, doc.FindEntity(2501).is_some());

    // Removal of first element (1)
    let removed_first = doc.RemoveEntity(1);
    jeeves_assert!(ctx, removed_first.is_ok());
    jeeves_assert_eq!(ctx, doc.EntityCount(), count - 2);
    jeeves_assert!(ctx, doc.FindEntity(1).is_none());

    // Removal of last element (5000)
    let removed_last = doc.RemoveEntity(count);
    jeeves_assert!(ctx, removed_last.is_ok());
    jeeves_assert_eq!(ctx, doc.EntityCount(), count - 3);
    jeeves_assert!(ctx, doc.FindEntity(count).is_none());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fenst, SketchConstraintSolverIterativeRelaxationAndDocumentIntegration, XplrExample, |ctx| {
    use crate::fenst::sketch::{SketchDocument, SketchPoint, SketchPrimitive};
    use crate::fenst::sketch_constraint::{ConstraintSolver, GeometricConstraintKind};

    // 1. Basic Coincident Constraint
    let mut solver = ConstraintSolver::New();
    let p0 = solver.AddPoint( SketchPoint::New( 0.0, 0.0 ), true); // fixed origin
    let p1 = solver.AddPoint( SketchPoint::New( 10.0, 20.0 ), false);

    solver.AddConstraint( GeometricConstraintKind::Coincident { _PtA: p0, _PtB: p1 });
    let res = solver.Solve( 20, 1e-6);
    jeeves_assert!( ctx, res._Converged);
    let resolvedP1 = solver.GetPoint( p1).unwrap();
    jeeves_assert!( ctx, resolvedP1.DistanceTo( SketchPoint::ORIGIN) < 1e-5);

    // 2. Horizontal and Distance (Length) Constraints
    let mut solver2 = ConstraintSolver::New();
    let pa = solver2.AddPoint( SketchPoint::New( 10.0, 10.0 ), true); // fixed
    let pb = solver2.AddPoint( SketchPoint::New( 25.0, 30.0 ), false); // free

    solver2.AddConstraint( GeometricConstraintKind::Horizontal { _PtA: pa, _PtB: pb });
    solver2.AddConstraint( GeometricConstraintKind::Distance { _PtA: pa, _PtB: pb, _Distance: 50.0 });
    let res2 = solver2.Solve( 50, 1e-6);
    jeeves_assert!( ctx, res2._Converged);

    let resolvedPb = solver2.GetPoint( pb).unwrap();
    jeeves_assert!( ctx, (resolvedPb._Y - 10.0).abs() < 1e-4, "Y must remain 10.0");
    jeeves_assert!( ctx, (resolvedPb._X - 60.0).abs() < 1e-4, "X must solve to 10 + 50 = 60");

    // 3. Perpendicular Constraint
    let mut solver3 = ConstraintSolver::New();
    let l1s = solver3.AddPoint( SketchPoint::New( 0.0, 0.0 ), true);
    let l1e = solver3.AddPoint( SketchPoint::New( 20.0, 0.0 ), true); // horizontal fixed
    let l2s = solver3.AddPoint( SketchPoint::New( 0.0, 0.0 ), true);
    let l2e = solver3.AddPoint( SketchPoint::New( 15.0, 15.0 ), false); // angled line

    solver3.AddConstraint( GeometricConstraintKind::Perpendicular {
        _Line1Start: l1s, _Line1End: l1e, _Line2Start: l2s, _Line2End: l2e,
    });
    let res3 = solver3.Solve( 30, 1e-6);
    jeeves_assert!( ctx, res3._Converged);
    let resolvedL2e = solver3.GetPoint( l2e).unwrap();
    jeeves_assert!( ctx, resolvedL2e._X.abs() < 1e-4, "L2 must become vertical, X ~ 0");
    jeeves_assert!( ctx, resolvedL2e._Y > 10.0, "L2 Y must be positive");

    // 4. Document Round-Trip Integration
    let mut doc = SketchDocument::New();
    let lineId = doc.AddLine( SketchPoint::New( 5.0, 10.0 ), SketchPoint::New( 35.0, 25.0 )).unwrap();
    let baseRev = doc.Revision();

    // Extracting with no constraints reports Unconstrained and preserves revision on apply.
    let (mut unconstrained, emptyMap) = ConstraintSolver::ExtractFromDocument( &doc);
    jeeves_assert_eq!( ctx, unconstrained.PointCount(), 2);
    let emptyRes = unconstrained.Solve( 20, 1e-6);
    jeeves_assert!( ctx, !emptyRes._Converged);
    jeeves_assert_eq!( ctx, emptyRes._Status, crate::fenst::sketch_constraint::SolverStatus::Unconstrained);
    jeeves_assert!( ctx, !unconstrained.ApplyToDocument( &mut doc, &emptyMap));
    jeeves_assert_eq!( ctx, doc.Revision(), baseRev);

    let (mut solverDoc, mapping) = ConstraintSolver::ExtractFromDocument( &doc);
    jeeves_assert_eq!( ctx, solverDoc.PointCount(), 2);

    // Apply horizontal constraint to line endpoints
    solverDoc.AddConstraint( GeometricConstraintKind::Horizontal { _PtA: 0, _PtB: 1 });
    let resDoc = solverDoc.Solve( 20, 1e-6);
    jeeves_assert!( ctx, resDoc._Converged);
    jeeves_assert_eq!( ctx, resDoc._Status, crate::fenst::sketch_constraint::SolverStatus::Converged);

    jeeves_assert!( ctx, solverDoc.ApplyToDocument( &mut doc, &mapping));
    jeeves_assert!( ctx, doc.Revision() > baseRev);
    // Re-applying identical solved coordinates must be a no-op.
    let afterRev = doc.Revision();
    jeeves_assert!( ctx, !solverDoc.ApplyToDocument( &mut doc, &mapping));
    jeeves_assert_eq!( ctx, doc.Revision(), afterRev);
    let modifiedLine = match doc.FindEntity( lineId).unwrap().Primitive() {
        SketchPrimitive::Line( l) => *l,
        _ => panic!( "Expected line primitive"),
    };
    jeeves_assert!( ctx, (modifiedLine._Start._Y - modifiedLine._End._Y).abs() < 1e-5, "Line endpoints must have equal Y");
    return Ok( Box::new( crate::fenst::example::ExampleText::New(
        "Solve sketch constraints", "example://Fenst/SketchConstraintSolverIterativeRelaxationAndDocumentIntegration", "txt",
        format!( "Original start (5, 10), end (35, 25).\nSolved endpoints: ({:.3}, {:.3}) and ({:.3}, {:.3}).", modifiedLine._Start._X, modifiedLine._Start._Y, modifiedLine._End._X, modifiedLine._End._Y),
    )));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fenst, HostExpiresOldFinishedJobsWithoutIdReuse, |ctx| {
    use crate::fenst::host::{ HeadlessHost, HostJobState, HostRequest, HostResponse };

    let mut host = HeadlessHost::WithJobLimit( 2);
    let     wait = |host: &mut HeadlessHost, job_id| {
        let mut tries = 0u32;
        while tries < 1000 {
            if let HostResponse::JobSnapshot { state, .. } = host.Handle( HostRequest::PollJob { job_id, since_seq: 0 })
                && state != HostJobState::Running
            {
                return state;
            }
            tries += 1;
            std::thread::sleep( std::time::Duration::from_millis( 1));
        }
        panic!( "Job {job_id} did not finish");
    };
    let     HostResponse::JobAccepted { job_id: j1, deduplicated: false } =
        host.Handle( HostRequest::RunRubeCycle { request_id: 10, cycles: 1 }) else { panic!() };
    jeeves_assert_eq!( ctx, wait( &mut host, j1), HostJobState::Completed);
    let     HostResponse::JobAccepted { job_id: j2, deduplicated: false } =
        host.Handle( HostRequest::RunRubeCycle { request_id: 11, cycles: 1 }) else { panic!() };
    jeeves_assert_eq!( ctx, wait( &mut host, j2), HostJobState::Completed);
    // Starting a third job evicts finished job j1 and its retry ID 10.
    let     HostResponse::JobAccepted { job_id: j3, deduplicated: false } =
        host.Handle( HostRequest::RunRubeCycle { request_id: 12, cycles: 1 }) else { panic!() };
    jeeves_assert_eq!( ctx, wait( &mut host, j3), HostJobState::Completed);
    jeeves_assert!( ctx, j1 < j2 && j2 < j3);
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::PollJob { job_id: j1, since_seq: 0 }), HostResponse::Rejected { .. }));
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::PollJob { job_id: j2, since_seq: 0 }), HostResponse::JobSnapshot { .. }));
    // Reusing request ID 10 after eviction starts a fresh, strictly higher job ID rather than resolving to j1.
    let     HostResponse::JobAccepted { job_id: j4, deduplicated: false } =
        host.Handle( HostRequest::RunRubeCycle { request_id: 10, cycles: 2 }) else { panic!() };
    jeeves_assert!( ctx, j4 > j3);
    jeeves_assert_eq!( ctx, wait( &mut host, j4), HostJobState::Completed);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, FrescoExampleResourceResolvesTypedSelections, |ctx| {
    use crate::fenst::fresco_properties::{FrescoProperties, FrescoTermValue};
    use crate::fenst::fresco_resource::{FRESCO_EXAMPLE_URI, OpenFrescoExample};
    use crate::fenst::XplrRegistry;
    use crate::silo::Arr;

    let registry = XplrRegistry::New();
    let (_, suite) = registry.OpenRoot("example://Fresco").unwrap();
    let children = suite.Children().unwrap();
    let mut found = false;
    children.Traverse(|node| {
        if node.Path() == FRESCO_EXAMPLE_URI {
            found = node.IsLeaf();
        }
    });
    jeeves_assert!(ctx, found);

    let doc = OpenFrescoExample(FRESCO_EXAMPLE_URI).unwrap();
    let scalar = FrescoProperties::ReadSelection(&doc, None, Arr::default()).unwrap();
    jeeves_assert_eq!(ctx, scalar.Name, "QuadraticRoot");
    jeeves_assert!(ctx, scalar.Shape.is_none());
    let first = FrescoProperties::ReadSelection(&doc, Some("Matrix_A"), [0, 0].as_slice().into()).unwrap();
    let second = FrescoProperties::ReadSelection(&doc, Some("Matrix_A"), [1, 0].as_slice().into()).unwrap();
    jeeves_assert!(ctx, matches!(first.Term.unwrap().Value, Ok(FrescoTermValue::Variable { name: "A[0,0]", .. })));
    jeeves_assert!(ctx, matches!(second.Term.unwrap().Value, Ok(FrescoTermValue::Variable { name: "A[1,0]", .. })));
    jeeves_assert!(ctx, FrescoProperties::ReadSelection(&doc, Some("Matrix_A"), [2, 0].as_slice().into()).is_err());
    jeeves_assert!(ctx, FrescoProperties::ReadSelection(&doc, Some("Matrix_A"), [0].as_slice().into()).is_err());
    jeeves_assert!(ctx, FrescoProperties::ReadSelection(&doc, Some("Missing"), Arr::default()).is_err());
    jeeves_assert!(ctx, OpenFrescoExample("example://Fresco/Unknown").is_none());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, FrescoLayoutInkCoordinatesAndTextBudgets, |ctx| {
    use crate::fenst::cask::Rect;
    use crate::fenst::{FrescoDocError, FrescoDocLimits, FrescoDocument, FrescoRoot,
        IMathFontMetrics, MathLayoutBuilder, MathLayoutLimits, MathTextMetrics, MockFontMetrics};
    use crate::fresco::{ExprRepos, TensorShape};
    use crate::silo::{Arr, Buff, IArr, Stash, USeg};

    /// Font-metrics test fixture whose ink extends left, right, above, and below the advance box.
    struct OverhangMetrics;
    impl IMathFontMetrics for OverhangMetrics {
        // Measure atom
        fn MeasureAtom(&self, text: &str, size: f32, bold: bool, italic: bool) -> MathTextMetrics {
            let mut metrics = MockFontMetrics.MeasureAtom(text, size, bold, italic);
            metrics.inkBounds = Rect::New(-3.0, -metrics.ascent - 2.0,
                metrics.width + 9.0, metrics.ascent + metrics.descent + 7.0);
            return metrics;
        }
    }
    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".into(), true);
    let one = repos.RealCreate(1.0);
    let two = repos.RealCreate(2.0);
    let half = repos.DivCreate(one, two);
    let exponent = repos.DivCreate(one, half);
    let power = repos.PowerCreate(x, exponent);
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("atom", x));
    roots.Push(FrescoRoot::Scalar("fractional exponent", power));
    roots.Push(FrescoRoot::Tensor("vector", TensorShape::Vector(2).unwrap(), Buff::FromDispenser(2, |_| power)));
    roots.Push(FrescoRoot::Tensor("matrix", TensorShape::Matrix(1, 2).unwrap(), Buff::FromDispenser(2, |_| power)));
    let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    USeg::FromLen(doc.RootCount()).Traverse(|root| {
        let layout = MathLayoutBuilder::New(&doc, &OverhangMetrics, root, 20.0).Build().unwrap();
        let bounds = layout.Bounds();
        layout.Occurrences().Arr().Traverse(|occ| {
            jeeves_assert!(ctx, bounds.Contains(occ._Bounds.x, occ._Bounds.y));
            jeeves_assert!(ctx, bounds.Contains(occ._Bounds.Right(), occ._Bounds.Bottom()));
            if let Some(coords) = occ._Coords {
                jeeves_assert_eq!(ctx, coords.Rank(), if root == 2 { 1 } else { 2 });
                jeeves_assert_eq!(ctx, coords.Indices().Size(), coords.Rank());
            }
        });
        if root == 0 {
            jeeves_assert!(ctx, bounds.x < 0.0 && bounds.y < 0.0);
            jeeves_assert_eq!(ctx, layout.HitTest(-1.0, 0.0), 0);
        }
        if root == 2 || root == 3 {
            let first = layout.Occurrences()[0]._Coords.unwrap();
            jeeves_assert_eq!(ctx, first.to_string(), if root == 2 { "[0]" } else { "[0, 0]" });
        }
    });

    /// Font-metrics test fixture that panics if a rejected name reaches text shaping.
    struct NoShaping;
    impl IMathFontMetrics for NoShaping {
        // Measure atom
        fn MeasureAtom(&self, _: &str, _: f32, _: bool, _: bool) -> MathTextMetrics {
            panic!("Rejected text reached the shaper");
        }
    }
    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("\u{03b1}".repeat(80), true);
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("utf8", x));
    let unicode = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    jeeves_assert!(ctx, MathLayoutBuilder::New(&unicode, &NoShaping, 0, 20.0).Build().is_err());

    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("abcd".into(), true);
    let refs = [x, x, x];
    let sum = repos.SumCreate(Arr::from(&refs), Arr::Empty());
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("sum", sum));
    let repeated = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    let limits = MathLayoutLimits { _MaxTotalTextBytes: 12, ..MathLayoutLimits::default() };
    jeeves_assert!(ctx, MathLayoutBuilder::New(&repeated, &MockFontMetrics, 0, 20.0)
        .WithLimits(limits).Build().is_err());
    let docLimits = FrescoDocLimits { _MaxTotalTextBytes: 12, ..FrescoDocLimits::default() };
    jeeves_assert_eq!(ctx, repeated.Validate(&docLimits), Err(FrescoDocError::TextBudgetExceeded));
    jeeves_assert_eq!(ctx, repeated.BuildEvalSnapshot(0, 0, &docLimits).err(),
                          Some(FrescoDocError::TextBudgetExceeded));
    let mut repos = ExprRepos::New();
    let x = repos.RealCreate(1.0);
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("r".repeat(1025), x));
    jeeves_assert_eq!(ctx, FrescoDocument::New(repos, roots.IntoBuff()).err(), Some(FrescoDocError::TextBudgetExceeded));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, FrescoViewerRejectsMalformedDocuments, |ctx| {
    use crate::fenst::{FrescoDocError, FrescoDocument, FrescoRoot};
    use crate::fresco::{ExprRepos, PowExpr, TensorShape};
    use crate::silo::{Buff, Stash, USeg};

    // Missing, extra and incorrectly partitioned power operands must fail before layout.
    USeg::FromLen(4).Traverse(|case| {
        let mut repos = ExprRepos::New();
        let one = repos.RealCreate(1.0);
        let count = [0, 1, 3, 2][case as usize];
        let partition = if case == 3 { 0 } else { count.min(1) };
        let root = repos.Store(Box::new(PowExpr::New(Buff::FromDispenser(count, |_| one), partition)));
        let mut roots = Stash::New();
        roots.Push(FrescoRoot::Scalar("bad power", root));
        jeeves_assert_eq!(ctx, FrescoDocument::New(repos, roots.IntoBuff()).err(), Some(FrescoDocError::InvalidArity(root)));
    });

    USeg::FromLen(3).Traverse(|case| {
        let mut repos = ExprRepos::New();
        let one = repos.RealCreate(1.0);
        let mut shape = TensorShape::Matrix(2, 2).unwrap();
        if case == 1 { shape.SetDim(0, 0); }
        if case == 2 { shape = TensorShape::Scalar(); }
        let mut roots = Stash::New();
        roots.Push(FrescoRoot::Tensor("bad tensor", shape, Buff::FromDispenser(1, |_| one)));
        let error = FrescoDocument::New(repos, roots.IntoBuff()).err();
        if case == 0 {
            jeeves_assert_eq!(ctx, error, Some(FrescoDocError::InvalidTensorElementCount { expected: 4, actual: 1 }));
        } else {
            jeeves_assert_eq!(ctx, error, Some(FrescoDocError::InvalidShape));
        }
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, FrescoViewerPreservesConstantsAndGrouping, |ctx| {
    use crate::fenst::{DelimiterKind, FrescoDocument, FrescoRoot, MathDrawCommand, MathLayoutBuilder, MockFontMetrics};
    use crate::fresco::{ExprRepos, LogicOp};
    use crate::silo::{IArr, Stash, USeg};

    let values = [0.0, -0.0, 0.00001, -1e-200, 1e200, std::f64::consts::PI];
    USeg::FromLen(values.len() as u32).Traverse(|i| {
        let mut repos = ExprRepos::New();
        let id = repos.RealCreate(values[i as usize]);
        let mut roots = Stash::New();
        roots.Push(FrescoRoot::Scalar("constant", id));
        let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
        let layout = MathLayoutBuilder::New(&doc, &MockFontMetrics, 0, 20.0).Build().unwrap();
        let MathDrawCommand::Text { text, .. } = &layout.Commands()[0] else { panic!("constant must be text"); };
        jeeves_assert_eq!(ctx, text.parse::<f64>().unwrap().to_bits(), values[i as usize].to_bits());
    });

    let mut repos = ExprRepos::New();
    let a = repos.VarCreate("a".into(), true);
    let b = repos.VarCreate("b".into(), true);
    let c = repos.VarCreate("c".into(), true);
    let or = repos.LogicCreate(LogicOp::Or, a, b);
    let and = repos.LogicCreate(LogicOp::And, or, c);
    let not = repos.LogicUnaryCreate(LogicOp::Not, or);
    let negative = repos.RealCreate(-2.0);
    let two = repos.RealCreate(2.0);
    let power = repos.PowerCreate(negative, two);
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("and", and));
    roots.Push(FrescoRoot::Scalar("not", not));
    roots.Push(FrescoRoot::Scalar("power", power));
    let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    let expected = ["(a || b) && c", "!(a || b)", "(-2)2"];
    USeg::FromLen(3).Traverse(|index| {
        let layout = MathLayoutBuilder::New(&doc, &MockFontMetrics, index, 20.0).Build().unwrap();
        let mut notation = String::new();
        layout.Commands().Arr().Traverse(|command| match command {
            MathDrawCommand::Text { text, .. } => notation.push_str(text),
            MathDrawCommand::Delimiter { kind: DelimiterKind::ParenthesisLeft, .. } => notation.push('('),
            MathDrawCommand::Delimiter { kind: DelimiterKind::ParenthesisRight, .. } => notation.push(')'),
            _ => {},
        });
        jeeves_assert_eq!(ctx, notation, expected[index as usize]);
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, FrescoViewerBoundsContainPlacedContent, |ctx| {
    use crate::fenst::{FrescoDocument, FrescoRoot, IMathFontMetrics, MathDrawCommand, MathLayoutBuilder, MockFontMetrics};
    use crate::fresco::{ExprRepos, TensorShape};
    use crate::silo::{Buff, IArr, Stash, USeg};

    let mut repos = ExprRepos::New();
    let one = repos.RealCreate(1.0);
    let two = repos.RealCreate(2.0);
    let fraction = repos.DivCreate(one, two);
    let mut roots = Stash::New();
    roots.Push(FrescoRoot::Scalar("fraction", fraction));
    roots.Push(FrescoRoot::Tensor("matrix", TensorShape::Matrix(2, 2).unwrap(), Buff::FromDispenser(4, |_| fraction)));
    roots.Push(FrescoRoot::Tensor("omissions", TensorShape::Matrix(20, 20).unwrap(), Buff::FromDispenser(400, |_| one)));
    let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();
    USeg::FromLen(doc.RootCount()).Traverse(|index| {
        let layout = MathLayoutBuilder::New(&doc, &MockFontMetrics, index, 20.0).Build().unwrap();
        let bounds = layout.Bounds();
        let contained = |x: f32, y: f32, w: f32, h: f32| {
            x >= bounds.x - 1e-4 && y >= bounds.y - 1e-4
                && x + w <= bounds.x + bounds.width + 1e-4
                && y + h <= bounds.y + bounds.height + 1e-4
        };
        layout.Occurrences().Arr().Traverse(|occ| {
            let r = occ._Bounds;
            jeeves_assert!(ctx, contained(r.x, r.y, r.width, r.height));
        });
        layout.Commands().Arr().Traverse(|command| match command {
            MathDrawCommand::Text { text, x, yBaseline, paragraphBaselineOffset, fontSize, isBold, isItalic, .. } => {
                let m = MockFontMetrics.MeasureAtom(text, *fontSize, *isBold, *isItalic);
                jeeves_assert!(ctx, contained(*x, yBaseline - paragraphBaselineOffset, m.width, m.ascent + m.descent));
            }
            MathDrawCommand::Rule { bounds: r, .. } | MathDrawCommand::Delimiter { bounds: r, .. } => {
                jeeves_assert!(ctx, contained(r.x, r.y, r.width, r.height));
            }
        });
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, FrescoDocumentValidationAndLimits, |ctx| {
    use crate::fenst::fresco_document::{
        FrescoDocError, FrescoDocLimits, FrescoDocument, FrescoRoot,
    };
    use crate::fresco::ExprRepos;
    use crate::silo::Stash;

    // 1. Valid Example Document
    let doc = FrescoDocument::CreateExample();
    jeeves_assert!(ctx, doc.Id() > 0);
    jeeves_assert_eq!(ctx, doc.Revision(), 1);
    jeeves_assert!(ctx, doc.RootCount() >= 6);

    let limits = FrescoDocLimits::default();
    jeeves_assert!(ctx, doc.Validate(&limits).is_ok());

    let root0 = doc.RootAt(0).unwrap();
    jeeves_assert_eq!(ctx, root0.Name(), "QuadraticRoot");
    jeeves_assert!(ctx, !root0.IsTensor());

    let mat_root = doc.RootAt(4).unwrap();
    jeeves_assert_eq!(ctx, mat_root.Name(), "Matrix_A");
    jeeves_assert!(ctx, mat_root.IsTensor());
    let shape = mat_root.Shape().unwrap();
    jeeves_assert_eq!(ctx, shape.Rank(), 2);
    jeeves_assert_eq!(ctx, shape.Dim(0), 2);
    jeeves_assert_eq!(ctx, shape.Dim(1), 2);

    // 2. Duplicate Root Names Rejection
    let mut repos = ExprRepos::New();
    let r1 = repos.RealCreate(1.0);
    let mut bad_roots = Stash::<FrescoRoot>::WithCapacity(2);
    bad_roots.Push(FrescoRoot::Scalar("DupName", r1));
    bad_roots.Push(FrescoRoot::Scalar("DupName", r1));
    let dup_err = FrescoDocument::New(repos, bad_roots.IntoBuff());
    jeeves_assert_eq!(
        ctx,
        dup_err.err(),
        Some(FrescoDocError::DuplicateRootName("DupName".to_string()))
    );

    // 3. Invalid ExprId Rejection
    let repos2 = ExprRepos::New();
    let mut invalid_roots = Stash::<FrescoRoot>::WithCapacity(1);
    invalid_roots.Push(FrescoRoot::Scalar("MissingNode", 9999));
    let invalid_err = FrescoDocument::New(repos2, invalid_roots.IntoBuff());
    jeeves_assert_eq!(ctx, invalid_err.err(), Some(FrescoDocError::InvalidExprId(9999)));

    // 4. Depth Limit Exceeded
    let mut deep_repos = ExprRepos::New();
    let mut cur = deep_repos.RealCreate(1.0);
    let one = deep_repos.RealCreate(1.0);
    crate::silo::USeg::FromLen(15).Traverse(|_| { cur = deep_repos.AddCreate(cur, one); });
    let mut deep_roots = Stash::<FrescoRoot>::WithCapacity(1);
    deep_roots.Push(FrescoRoot::Scalar("DeepRoot", cur));
    let deep_doc = FrescoDocument::New(deep_repos, deep_roots.IntoBuff()).unwrap();
    let tight_limits = FrescoDocLimits {
        _MaxDepth: 5,
        _MaxNodes: 10_000,
        _MaxRoots: 256,
        ..FrescoDocLimits::default()
    };
    jeeves_assert_eq!(
        ctx,
        deep_doc.Validate(&tight_limits).err(),
        Some(FrescoDocError::DepthExceeded(5))
    );
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, MathLayoutScalarFormulaAndPrecedence, |ctx| {
    use crate::fenst::fresco_document::{FrescoDocument, FrescoRoot};
    use crate::fenst::math_layout::{
        DelimiterKind, MathDrawCommand, MathLayoutBuilder, MockFontMetrics,
    };
    use crate::fresco::ExprRepos;
    use crate::silo::Stash;

    let metrics = MockFontMetrics;

    // 1. Layout Quadratic Formula from Built-in Example
    let doc = FrescoDocument::CreateExample();
    let quad_layout = MathLayoutBuilder::New(&doc, &metrics, 0, 16.0)
        .Build()
        .expect("Quadratic layout should succeed");

    let b = quad_layout.Bounds();
    jeeves_assert!(ctx, b.width > 20.0);
    jeeves_assert!(ctx, b.height > 20.0);
    jeeves_assert!(ctx, quad_layout.Commands().Size() > 0);
    jeeves_assert!(ctx, quad_layout.Occurrences().Size() > 0);

    // Verify fraction rule is present
    let mut found_fraction_rule = false;
    let cmd_arr = quad_layout.Commands();
    let mut c = 0u32;
    while c < cmd_arr.Size() {
        if let MathDrawCommand::Rule { bounds, .. } = &cmd_arr[c]
            && bounds.width > 10.0
        {
            found_fraction_rule = true;
            break;
        }
        c += 1;
    }
    jeeves_assert!(ctx, found_fraction_rule);

    // 2. Fixture: a - (b - c) must wrap the subtrahend (b - c) in parentheses
    let mut repos = ExprRepos::New();
    let var_a = repos.VarCreate("a".to_string(), true);
    let var_b = repos.VarCreate("b".to_string(), true);
    let var_c = repos.VarCreate("c".to_string(), true);

    let b_minus_c = repos.DiffCreate(var_b, var_c);
    let a_minus_b_minus_c = repos.DiffCreate(var_a, b_minus_c);

    let mut roots = Stash::<FrescoRoot>::WithCapacity(1);
    roots.Push(FrescoRoot::Scalar("SubDiff", a_minus_b_minus_c));
    let diff_doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();

    let diff_layout = MathLayoutBuilder::New(&diff_doc, &metrics, 0, 16.0)
        .Build()
        .expect("Diff layout should succeed");

    let mut found_left_paren = false;
    let mut found_right_paren = false;
    let dcmd_arr = diff_layout.Commands();
    let mut k = 0u32;
    while k < dcmd_arr.Size() {
        if let MathDrawCommand::Delimiter { kind, .. } = &dcmd_arr[k] {
            if *kind == DelimiterKind::ParenthesisLeft {
                found_left_paren = true;
            }
            if *kind == DelimiterKind::ParenthesisRight {
                found_right_paren = true;
            }
        }
        k += 1;
    }
    jeeves_assert!(ctx, found_left_paren, "a - (b - c) must have left paren");
    jeeves_assert!(ctx, found_right_paren, "a - (b - c) must have right paren");

    // 3. Hit testing: verify picking an occurrence inside bounding box
    let occ0 = &diff_layout.Occurrences()[0];
    let hit = diff_layout.HitTest(occ0._Bounds.x + 2.0, occ0._Bounds.y + 2.0);
    jeeves_assert!(ctx, hit != u32::MAX);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, MathLayoutTensorGridWindowAndOmission, |ctx| {
    use crate::fenst::fresco_document::{FrescoDocument, FrescoRoot};
    use crate::fenst::math_layout::{
        DelimiterKind, MathDrawCommand, MathLayoutBuilder, MathLayoutLimits, MockFontMetrics,
    };
    use crate::fresco::{ExprRepos, TensorShape};
    use crate::silo::Stash;

    let metrics = MockFontMetrics;

    // 1. 2x2 Matrix Layout from Built-in Example
    let doc = FrescoDocument::CreateExample();
    let mat_layout = MathLayoutBuilder::New(&doc, &metrics, 4, 14.0)
        .Build()
        .expect("Matrix layout should succeed");

    let b = mat_layout.Bounds();
    jeeves_assert!(ctx, b.width > 10.0);
    jeeves_assert!(ctx, b.height > 10.0);

    // Verify bracket delimiters for matrix
    let mut found_bracket_left = false;
    let mut found_bracket_right = false;
    let cmds = mat_layout.Commands();
    let mut i = 0u32;
    while i < cmds.Size() {
        if let MathDrawCommand::Delimiter { kind, .. } = &cmds[i] {
            if *kind == DelimiterKind::BracketLeft {
                found_bracket_left = true;
            }
            if *kind == DelimiterKind::BracketRight {
                found_bracket_right = true;
            }
        }
        i += 1;
    }
    jeeves_assert!(ctx, found_bracket_left);
    jeeves_assert!(ctx, found_bracket_right);

    // 2. Large 20x20 matrix capped at 16x16 window with explicit omitted counts
    let mut repos = ExprRepos::New();
    let one = repos.RealCreate(1.0);
    let mut elems = Stash::<u32>::WithCapacity(400);
    crate::silo::USeg::FromLen(400).Traverse(|_| elems.Push(one));
    let shape_20x20 = TensorShape::Matrix(20, 20).unwrap();
    let mut big_roots = Stash::<FrescoRoot>::WithCapacity(1);
    big_roots.Push(FrescoRoot::Tensor("BigMatrix", shape_20x20, elems.IntoBuff()));
    let big_doc = FrescoDocument::New(repos, big_roots.IntoBuff()).unwrap();

    let limits = MathLayoutLimits {
        _MaxDepth:          64,
        _MaxBoxes:          4096,
        _MaxOccurrences:    2048,
        _MaxGridRows:       16,
        _MaxGridCols:       16,
        _MaxIdentifierLen:  128,
        _MaxTotalTextBytes: 65536,
    };

    let big_layout = MathLayoutBuilder::New(&big_doc, &metrics, 0, 14.0)
        .WithLimits(limits)
        .Build()
        .expect("Big matrix layout should succeed");

    // Verify omitted count marker in draw commands
    let mut found_omitted_label = false;
    let big_cmds = big_layout.Commands();
    let mut j = 0u32;
    while j < big_cmds.Size() {
        if let MathDrawCommand::Text { text, .. } = &big_cmds[j]
            && text.contains("(+4 rows)")
        {
            found_omitted_label = true;
            break;
        }
        j += 1;
    }
    jeeves_assert!(ctx, found_omitted_label, "Big matrix must show omitted rows label");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!(Fenst, MathLayoutFractionalExponentBoundsAndTextBudgets, |ctx| {
    use crate::fenst::fresco_document::{FrescoDocument, FrescoRoot};
    use crate::fenst::math_layout::{
        MathLayoutBuilder, MathLayoutLimits, MockFontMetrics,
    };
    use crate::fresco::{ExprRepos, TensorShape};
    use crate::silo::Stash;

    let metrics = MockFontMetrics;

    // 1. Issue 1: Power with nested fractional exponent must union vertical extents
    let mut repos = ExprRepos::New();
    let x = repos.VarCreate("x".to_string(), false);
    let a = repos.VarCreate("a".to_string(), false);
    let b = repos.VarCreate("b".to_string(), false);
    let c = repos.VarCreate("c".to_string(), false);
    let d = repos.VarCreate("d".to_string(), false);

    let frac1 = repos.DivCreate(a, b);
    let frac2 = repos.DivCreate(c, d);
    let nested_exp = repos.DivCreate(frac1, frac2); // (a/b) / (c/d)
    let pow_expr = repos.PowerCreate(x, nested_exp);

    let mut roots = Stash::<FrescoRoot>::WithCapacity(1);
    roots.Push(FrescoRoot::Scalar("NestedPow", pow_expr));
    let doc = FrescoDocument::New(repos, roots.IntoBuff()).unwrap();

    let layout = MathLayoutBuilder::New(&doc, &metrics, 0, 20.0)
        .Build()
        .expect("Nested fractional exponent layout should build successfully");

    let total_bounds = layout.Bounds();
    let occurrences = layout.Occurrences();
    let mut i = 0u32;
    while i < occurrences.Size() {
        let occ = &occurrences[i];
        let occ_bottom = occ._Bounds.y + occ._Bounds.height;
        let total_bottom = total_bounds.y + total_bounds.height;
        jeeves_assert!(
            ctx,
            occ_bottom <= total_bottom + 0.01,
            format!(
                "Occurrence {} bottom {} must not exceed total bounds bottom {}",
                i, occ_bottom, total_bottom
            )
        );
        jeeves_assert!(
            ctx,
            occ._Bounds.y >= total_bounds.y - 0.01,
            format!(
                "Occurrence {} top {} must not exceed total bounds top {}",
                i, occ._Bounds.y, total_bounds.y
            )
        );
        i += 1;
    }

    // 2. Issue 4: Vector coordinates must report rank 1 (vec![r]) instead of [row, col]
    let mut vec_repos = ExprRepos::New();
    let e0 = vec_repos.RealCreate(1.0);
    let e1 = vec_repos.RealCreate(2.0);
    let e2 = vec_repos.RealCreate(3.0);
    let mut vec_elems = Stash::<u32>::WithCapacity(3);
    vec_elems.Push(e0);
    vec_elems.Push(e1);
    vec_elems.Push(e2);
    let vec_shape = TensorShape::Vector(3).unwrap();
    let mut vec_roots = Stash::<FrescoRoot>::WithCapacity(1);
    vec_roots.Push(FrescoRoot::Tensor("VectorTest", vec_shape, vec_elems.IntoBuff()));
    let vec_doc = FrescoDocument::New(vec_repos, vec_roots.IntoBuff()).unwrap();

    let vec_layout = MathLayoutBuilder::New(&vec_doc, &metrics, 0, 14.0)
        .Build()
        .expect("Vector layout should succeed");

    let vec_occs = vec_layout.Occurrences();
    let mut k = 0u32;
    while k < vec_occs.Size() {
        let occ = &vec_occs[k];
        let coords = occ._Coords.as_ref().expect("Vector cell must have coordinates");
        jeeves_assert_eq!(ctx, coords.Rank(), 1, "Vector coordinates must be rank 1");
        jeeves_assert_eq!(ctx, coords.Indices()[0], k);
        k += 1;
    }

    // 3. Issue 5: Text processing bounds: max identifier length and total text byte limits
    let mut id_repos = ExprRepos::New();
    let long_name = "x".repeat(150);
    let long_var = id_repos.VarCreate(long_name, false);
    let mut id_roots = Stash::<FrescoRoot>::WithCapacity(1);
    id_roots.Push(FrescoRoot::Scalar("LongVar", long_var));
    let id_doc = FrescoDocument::New(id_repos, id_roots.IntoBuff()).unwrap();

    let id_limits = MathLayoutLimits {
        _MaxIdentifierLen: 100,
        ..MathLayoutLimits::default()
    };
    let id_err = MathLayoutBuilder::New(&id_doc, &metrics, 0, 14.0)
        .WithLimits(id_limits)
        .Build();
    jeeves_assert!(ctx, id_err.is_err(), "Long identifier should be rejected by layout");
    if let Err(msg) = id_err {
        jeeves_assert!(ctx, msg.contains("exceeds maximum allowed length"));
    }

    // Total text byte budget
    let byte_limits = MathLayoutLimits {
        _MaxTotalTextBytes: 3,
        ..MathLayoutLimits::default()
    };
    let byte_err = MathLayoutBuilder::New(&doc, &metrics, 0, 14.0)
        .WithLimits(byte_limits)
        .Build();
    jeeves_assert!(ctx, byte_err.is_err(), "Exceeding text budget should be rejected");
    if let Err(msg) = byte_err {
        jeeves_assert!(ctx, msg.contains("text byte budget exceeded"));
    }
});

//-------------------------------------------------------------------------------------------------
// XplrExample protocol demonstration types and tests

/// Test provider leaf owning a name, URI, text content, and file extension.
#[derive(Clone)]
struct DemoProtocolLeaf
{
    name:      String,
    path:      String,
    content:   String,
    extension: String,
}

impl DemoProtocolLeaf
{
    // Construct DemoProtocolLeaf
    fn new(name: impl Into<String>, path: impl Into<String>, content: impl Into<String>, extension: impl Into<String>) -> Self
    {
        Self {
            name:      name.into(),
            path:      path.into(),
            content:   content.into(),
            extension: extension.into(),
        }
    }
}

impl Xplr for DemoProtocolLeaf
{
    fn Name(&self) -> &str { &self.name }
    fn Path(&self) -> &str { &self.path }
    fn IsLeaf(&self) -> bool { true }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { Some(self) }
}

impl LeafXplr for DemoProtocolLeaf
{
    fn Size(&self) -> u64 { self.content.len() as u64 }
    fn Extension(&self) -> &str { &self.extension }

    // Read a bounded chunk of leaf content
    fn ReadChunk(&self, offset: u64, length: u32) -> Result<crate::fenst::StreamChunk, String>
    {
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(self.content.len());
        let end = start.saturating_add(length as usize).min(self.content.len());
        Ok(crate::fenst::StreamChunk::New(
            self.path.clone(),
            offset,
            self.Size(),
            self.content[start..end].to_string(),
        ))
    }
}

/// Intermediate protocol branch used by the explorer demonstration.
#[derive(Clone)]
struct DemoProtocolSubsystemBranch
{
    path: String,
}

impl Xplr for DemoProtocolSubsystemBranch
{
    fn Name(&self) -> &str { "Subsystem" }
    fn Path(&self) -> &str { &self.path }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
}

impl BranchXplr for DemoProtocolSubsystemBranch
{
    fn Children(&self) -> Result<crate::silo::Buff<Box<dyn Xplr>>, String>
    {
        let mut stash = crate::silo::Stash::New();
        stash.Push(Box::new(DemoProtocolLeaf::new(
            "Config",
            format!("{}/Config", self.path),
            "workers = 8\nenabled = true",
            "toml",
        )) as Box<dyn Xplr>);
        stash.Push(Box::new(DemoProtocolLeaf::new(
            "Status",
            format!("{}/Status", self.path),
            "online: 100%",
            "txt",
        )) as Box<dyn Xplr>);
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String> { Ok(2) }
}

/// Root explorer for the protocol demonstration hierarchy.
#[derive(Clone)]
struct DemoProtocolRoot
{
    path: String,
}

impl Xplr for DemoProtocolRoot
{
    fn Name(&self) -> &str { "XplrExampleProtocolDemo" }
    fn Path(&self) -> &str { &self.path }
    fn IsLeaf(&self) -> bool { false }
    fn Branch(&self) -> Option<&dyn BranchXplr> { Some(self) }
}

impl BranchXplr for DemoProtocolRoot
{
    fn Children(&self) -> Result<crate::silo::Buff<Box<dyn Xplr>>, String>
    {
        let mut stash = crate::silo::Stash::New();
        stash.Push(Box::new(DemoProtocolLeaf::new(
            "Manifest",
            format!("{}/Manifest", self.path),
            "{\"protocol\": \"XplrExample\", \"status\": \"ready\"}",
            "json",
        )) as Box<dyn Xplr>);
        stash.Push(Box::new(DemoProtocolSubsystemBranch {
            path: format!("{}/Subsystem", self.path),
        }) as Box<dyn Xplr>);
        Ok(stash.IntoBuff())
    }

    fn ChildCount(&self) -> Result<u32, String> { Ok(2) }
}

// 1. Inspectable example conforming to XplrExample protocol in Fenst
jeeves_test!(Fenst, XplrExampleProtocolDemo, XplrExample, |ctx| {
    jeeves_assert!(ctx, true, "XplrExample protocol execution started");

    let root = DemoProtocolRoot {
        path: "example://Fenst/XplrExampleProtocolDemo".to_string(),
    };

    jeeves_assert_eq!(ctx, root.Name(), "XplrExampleProtocolDemo");
    jeeves_assert_eq!(ctx, root.Path(), "example://Fenst/XplrExampleProtocolDemo");

    let children = root.Children().expect("Demo root children should succeed");
    jeeves_assert_eq!(ctx, children.Len(), 2);

    return Ok(Box::new(root) as Box<dyn Xplr + Send>);
});

// 2. Comprehensive verification of the XplrExample protocol lifecycle and consumers
jeeves_test!(Fenst, XplrExampleProtocolDemonstration, |ctx| {
    use crate::cove::TestContext;
    use crate::fenst::cask2d::{Cask2dLayout, Cask2dOptions};
    use crate::fenst::example::{XplrExample, XplrExampleResult};
    use crate::fenst::provider::XplrRegistry;

    // A. Dynamic Discovery in inventory
    let all = XplrExample::Registered();
    let mut found = None;
    all.Traverse(|ex| {
        if ex.suite == "Fenst" && ex.name == "XplrExampleProtocolDemo" {
            found = Some(*ex);
        }
    });
    jeeves_assert!(ctx, found.is_some(), "XplrExampleProtocolDemo must be registered in inventory");
    let example = found.unwrap();

    // B. Direct execution: Run() produces Box<dyn Xplr + Send>
    let executed = example.Run().expect("Example Run should succeed");
    jeeves_assert_eq!(ctx, executed.Name(), "XplrExampleProtocolDemo");
    jeeves_assert_eq!(ctx, executed.Path(), "example://Fenst/XplrExampleProtocolDemo");
    jeeves_assert!(ctx, !executed.IsLeaf());

    // C. URI Resolution via XplrRegistry
    let registry = XplrRegistry::New();
    let (scheme, root_branch) = registry
        .OpenRoot("example://Fenst/XplrExampleProtocolDemo")
        .expect("OpenRoot on example://Fenst/XplrExampleProtocolDemo should succeed");
    jeeves_assert_eq!(ctx, scheme, "example");
    jeeves_assert_eq!(ctx, root_branch.Name(), "XplrExampleProtocolDemo");

    // D. Hierarchical branch traversal
    let children = root_branch.Children().expect("Root branch should produce children");
    jeeves_assert_eq!(ctx, children.Len(), 2);
    jeeves_assert_eq!(ctx, children[0].Name(), "Manifest");
    jeeves_assert_eq!(ctx, children[1].Name(), "Subsystem");

    // E. Deep URI navigation into sub-branches
    let (_, sub_branch) = registry
        .OpenRoot("example://Fenst/XplrExampleProtocolDemo/Subsystem")
        .expect("OpenRoot on sub-branch should succeed");
    jeeves_assert_eq!(ctx, sub_branch.Name(), "Subsystem");
    let sub_children = sub_branch.Children().expect("Subsystem children");
    jeeves_assert_eq!(ctx, sub_children.Len(), 2);
    jeeves_assert_eq!(ctx, sub_children[0].Name(), "Config");
    jeeves_assert_eq!(ctx, sub_children[1].Name(), "Status");

    // F. Leaf protocol & chunk streaming
    let manifest_leaf = children[0].Leaf().expect("Manifest should be a leaf");
    jeeves_assert_eq!(ctx, manifest_leaf.Extension(), "json");
    let chunk = manifest_leaf.ReadChunk(0, 128).expect("Chunk read should succeed");
    jeeves_assert!(ctx, chunk.Content().contains("XplrExample"));
    jeeves_assert!(ctx, chunk.IsEof());

    // G. Visual 2D Layout generation via Cask2D engine
    let opts = Cask2dOptions::default();
    let layout = Cask2dLayout::FromUri("example://Fenst/XplrExampleProtocolDemo", &opts)
        .expect("Cask2dLayout::FromUri should succeed for XplrExample");
    jeeves_assert!(ctx, layout.Bounds().width > 0.0);
    jeeves_assert!(ctx, layout.Bounds().height > 0.0);
    jeeves_assert!(ctx, !layout.Nodes().is_empty());

    // H. Failure isolation: assertion failures inside Run() are caught safely
    fn FailingAssertionExample(ctx: &mut TestContext) -> XplrExampleResult
    {
        jeeves_assert!(ctx, false, "Demonstrating failed assertion isolation");
        Ok(Box::new(DemoProtocolRoot { path: "example://Mock/Fail".to_string() }))
    }
    let failed_ex = XplrExample {
        suite: "Fenst",
        name:  "FailingAssertion",
        func:  FailingAssertionExample,
    };
    let run_err = failed_ex.Run();
    jeeves_assert!(ctx, run_err.is_err());
    if let Err(err_msg) = run_err {
        jeeves_assert!(ctx, err_msg.contains("assertion(s) failed"));
    }
});

// Comprehensive verification of Math View tensor operation intent, scalar replacement, evaluation controller, and SVG export
jeeves_test!(Fenst, MathViewTensorIntentScalarReplacementAndExport, |ctx| {
    use crate::fenst::fresco_document::{FrescoDocLimits, FrescoDocument, FrescoRoot, TensorOpIntent};
    use crate::fenst::fresco_properties::{FrescoEvalController, StaleEvalError};
    use crate::fenst::math_layout::{MathExportOptions, MathLayoutBuilder, MockFontMetrics};
    use crate::fresco::{EvalLimits, ExprRepos, TensorShape};
    use crate::silo::Buff;

    // 1. Build document with scalar root and tensor root retaining operation intent
    let mut repo = ExprRepos::New();
    let x = repo.VarCreate("x".to_string(), true);
    let one = repo.RealCreate(1.0);
    let expr0 = repo.AddCreate(x, one);

    let matShape = TensorShape::Matrix(2, 2).unwrap();
    let vecShape = TensorShape::Vector(2).unwrap();
    let mut matElems = crate::silo::Stash::WithCapacity(4);
    matElems.Push(repo.RealCreate(1.0));
    matElems.Push(repo.RealCreate(2.0));
    matElems.Push(repo.RealCreate(3.0));
    matElems.Push(repo.RealCreate(4.0));

    let mut roots = crate::silo::Stash::WithCapacity(3);
    roots.Push(FrescoRoot::Scalar("LinearFormula", expr0));
    roots.Push(FrescoRoot::Tensor("Matrix_A", matShape, matElems.IntoBuff()));
    roots.Push(FrescoRoot::TensorWithIntent(
        "MatrixVecProd",
        vecShape,
        Buff::FromArr(crate::silo::Arr::from(&[expr0, expr0])),
        TensorOpIntent::MatrixMultiply {
            lhsName: "Matrix_A".to_string(),
            rhsName: "v".to_string(),
        },
    ));

    let doc = FrescoDocument::New(repo, roots.IntoBuff()).unwrap();
    jeeves_assert_eq!(ctx, doc.Revision(), 1);
    jeeves_assert_eq!(ctx, doc.RootCount(), 3);

    // 2. Compact Tensor Intent Layout vs Grid Layout
    let metrics = MockFontMetrics;
    // Root 2: MatrixVecProd has intent MatrixMultiply
    let intentLayout = MathLayoutBuilder::New(&doc, &metrics, 2, 16.0)
        .Build()
        .expect("build intent layout");
    jeeves_assert!(ctx, intentLayout.Bounds().width > 0.0);
    jeeves_assert!(ctx, intentLayout.Bounds().height > 0.0);
    let displayText = intentLayout.ExportDisplayText(500).expect("export text");
    jeeves_assert!(ctx, displayText.contains("MatrixVecProd"));
    jeeves_assert!(ctx, displayText.contains("Matrix_A"));
    jeeves_assert!(ctx, displayText.contains("v"));

    // 3. Isolated Scalar Text Replacement
    let docLimits = FrescoDocLimits::default();
    // A. Successful candidate publication produces revision 2 without mutating doc 1
    let newDoc = doc
        .ReplaceScalarRootByName("LinearFormula", "x^2 + 5", &docLimits)
        .expect("replace scalar root");
    jeeves_assert_eq!(ctx, newDoc.Id(), doc.Id());
    jeeves_assert_eq!(ctx, newDoc.Revision(), 2);
    jeeves_assert_eq!(ctx, doc.Revision(), 1); // Original document remains untouched

    // B. Candidate parse failure leaves document, revision, roots, and symbol lookup unchanged
    let failedDoc = doc.ReplaceScalarRootByName("LinearFormula", "x + * / 5", &docLimits);
    jeeves_assert!(ctx, failedDoc.is_err());
    jeeves_assert_eq!(ctx, doc.Revision(), 1);
    jeeves_assert_eq!(ctx, doc.Repos().FindVar("x"), x);

    // C. Candidate replacement of tensor root is rejected
    let tensorReplaceErr = doc.ReplaceScalarRootByName("Matrix_A", "x + 1", &docLimits);
    jeeves_assert!(ctx, tensorReplaceErr.is_err());

    // 4. Numeric Binding and Evaluation Controller with Generation Tagging & Stale Result Rejection
    let mut controller = FrescoEvalController::New(&doc);
    let bGen1 = controller.SetBinding("x", 10.0);
    jeeves_assert_eq!(ctx, bGen1, 2);

    let req1 = controller.CreateRequest(0, None);
    jeeves_assert_eq!(ctx, req1._RequestGeneration, 1);
    jeeves_assert_eq!(ctx, req1._BindingGeneration, 2);
    jeeves_assert_eq!(ctx, req1._DocumentRevision, 1);

    let limits = EvalLimits::default();
    let resp1 = controller.EvaluateRequest(&doc, &req1, &limits);
    jeeves_assert_eq!(ctx, resp1._Result, Ok(11.0)); // 10.0 + 1.0 = 11.0

    // Accept valid response
    let acceptedVal = controller.AcceptResponse(&resp1).expect("accept response 1");
    jeeves_assert_eq!(ctx, acceptedVal, 11.0);

    // Stale result rejection: Stale binding generation
    let req2 = controller.CreateRequest(0, None);
    let resp2 = controller.EvaluateRequest(&doc, &req2, &limits);
    // User updates binding before resp2 arrives
    controller.SetBinding("x", 20.0);
    let staleBindingErr = controller.AcceptResponse(&resp2);
    jeeves_assert!(ctx, matches!(staleBindingErr, Err(StaleEvalError::StaleBindingGeneration { .. })));

    // Stale result rejection: Stale document revision
    controller.SyncDocument(&newDoc);
    let req3 = controller.CreateRequest(0, None);
    let mut resp3 = controller.EvaluateRequest(&newDoc, &req3, &limits);
    // Simulate delayed response with old document revision
    resp3._DocumentRevision = 1;
    let staleDocErr = controller.AcceptResponse(&resp3);
    jeeves_assert!(ctx, matches!(staleDocErr, Err(StaleEvalError::StaleDocumentRevision { .. })));

    // 5. SVG Export: XML escaping, output budget, and geometry fidelity
    let scalarLayout = MathLayoutBuilder::New(&doc, &metrics, 0, 16.0)
        .Build()
        .expect("scalar layout");

    let defaultSvgOpts = MathExportOptions::default();
    let svg = scalarLayout.ExportSvg(&defaultSvgOpts).expect("export svg");
    jeeves_assert!(ctx, svg.starts_with("<svg"));
    jeeves_assert!(ctx, svg.contains("</svg>"));
    jeeves_assert!(ctx, svg.contains("<text"));

    // Output budget enforcement
    let budgetSvgOpts = MathExportOptions {
        _MaxOutputBytes: 40,
        ..MathExportOptions::default()
    };
    let budgetErr = scalarLayout.ExportSvg(&budgetSvgOpts);
    jeeves_assert!(ctx, budgetErr.is_err());
    jeeves_assert!(ctx, budgetErr.unwrap_err().contains("budget"));

    let displayBudgetErr = scalarLayout.ExportDisplayText(3);
    jeeves_assert!(ctx, displayBudgetErr.is_err());
});

//-------------------------------------------------------------------------------------------------
