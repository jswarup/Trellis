//! Gate ensuring every production `unsafe {` block has a `// SAFETY:` invariant comment.
#![allow(non_snake_case)]

use std::path::Path;

#[test]
fn AllProductionUnsafeBlocksHaveSafetyComments()
{
    let mut missing = Vec::new();
    collect_missing(Path::new("src"), &mut missing);
    assert!(
        missing.is_empty(),
        "Found production `unsafe {{` without nearby `// SAFETY:` comment:\n{}",
        missing.join("\n")
    );
}

fn collect_missing(dir: &Path, missing: &mut Vec<String>)
{
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("_test") {
                continue;
            }
            collect_missing(&path, missing);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs")
            || path.file_name().and_then(|n| n.to_str()) == Some("_tests.rs")
        {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            if contains_unsafe_block(line) {
                let start = idx.saturating_sub(4);
                let has_safety = lines[start..=idx].iter().any(|l| l.contains("SAFETY:"));
                if !has_safety {
                    missing.push(format!("{}:{}: {}", path.display(), idx + 1, line.trim()));
                }
            }
        }
    }
}

fn contains_unsafe_block(line: &str) -> bool
{
    let mut rest = line;
    while let Some(pos) = rest.find("unsafe") {
        let before_ok = pos == 0
            || !rest.as_bytes()[pos - 1].is_ascii_alphanumeric()
                && rest.as_bytes()[pos - 1] != b'_';
        let after = rest[pos + 6..].trim_start();
        if before_ok && after.starts_with('{') {
            return true;
        }
        rest = &rest[pos + 6..];
    }
    false
}
