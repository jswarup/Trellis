//! Parity gate verifying Python `.pyi` stubs match `src/parvis/python/` exports
//! and versioned benchmark baseline JSON parses cleanly.
#![allow(non_snake_case)]

use std::path::Path;
use trellislib::flux::{FieldImp, FixedStream, IFluxImportSource};
use trellislib::shard::{JsonGrammar, JsonParseCtx, Parser};

struct DiscardSink;
impl IFluxImportSource for DiscardSink {}

#[test]
fn PythonStubMatchesExportsAndPerfBaselineParses()
{
    let pyi = std::fs::read_to_string(Path::new("truss/kaa/trellis/__init__.pyi"))
        .expect("truss/kaa/trellis/__init__.pyi must exist");

    // Check top-level pyfunctions in src/parvis/python/mod.rs
    let py_mod = std::fs::read_to_string(Path::new("src/parvis/python/mod.rs"))
        .expect("src/parvis/python/mod.rs must exist");
    let mut prev_was_pyfn = false;
    for line in py_mod.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("#[pyfunction") {
            prev_was_pyfn = true;
            continue;
        }
        if prev_was_pyfn
            && let Some(rest) = trimmed.strip_prefix("pub fn ")
        {
            let name = rest.split('(').next().unwrap().trim();
            let decl = format!("def {name}(");
            assert!(pyi.contains(&decl), "Missing Python stub declaration: {decl}");
            prev_was_pyfn = false;
        }
    }

    // Check every #[pyclass(name = "...")] across src/parvis/python/*.rs
    for entry in std::fs::read_dir("src/parvis/python").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for line in text.lines() {
            if let Some(idx) = line.find("#[pyclass(") {
                let slice = &line[idx..];
                if let Some(n_idx) = slice.find("name = \"") {
                    let after = &slice[n_idx + 8..];
                    if let Some(end) = after.find('"') {
                        let cls = &after[..end];
                        let decl = format!("class {cls}");
                        assert!(pyi.contains(&decl), "Missing Python stub class {decl} from {}", path.display());
                    }
                }
            }
        }
    }

    // Verify wiki/perf/baselines.json parses cleanly with shard::JsonGrammar
    let json = std::fs::read_to_string(Path::new("wiki/perf/baselines.json"))
        .expect("wiki/perf/baselines.json must exist");
    let mut stream = FixedStream::from(json.as_str());
    let mut parser = Parser::New(&mut stream);
    let mut sink = DiscardSink;
    let mut ctx = JsonParseCtx::New(FieldImp::FluxSource(&mut sink));
    assert!(
        parser.ParseGrammar(&JsonGrammar, &mut ctx, 0).is_some(),
        "wiki/perf/baselines.json must be valid JSON"
    );
}
