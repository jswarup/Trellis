// e57_load.rs ------------------------------------------------------------------------------------
//! Run `cargo run --release --example e57_load` from the Trellis root for SampleHouse.
//! Pass a directory or a single E57 path after `--` to select another input.
#![allow( non_snake_case)]

use std::path::{ Path, PathBuf };
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use trellislib::fleck::{ BBox3f, E57Reader };
use trellislib::silo::{ IArr, Stash };

// Executable E57 scan loading with point counts, metadata, and elapsed-time reporting.

//-------------------------------------------------------------------------------------------------

// Load the requested resource
fn  Load( path: &Path) -> Result<u32, String>
{
    let     start  = Instant::now();
    let     reader = E57Reader::Open( path)?;
    let     mut bounds = BBox3f::Empty();
    let     mut count  = 0;
    reader.Visit( &AtomicBool::new( false), |range, points| {
        assert_eq!( range.First(), count);
        count += points.Size();
        points.Traverse( |p| bounds.Extend( p.Position));
    })?;
    println!( "{}   {count} points in {:.3}s   {:?} to {:?}",
        path.display(), start.elapsed().as_secs_f64(), bounds.Min(), bounds.Max());
    Ok( count)
}

// Run the program entry point
fn  main() -> Result<(), String>
{
    let     input = std::env::args_os().nth( 1).map( PathBuf::from);
    let     fallback = input.is_none() && !Path::new( "workdir/SampleHouse").is_dir();
    let     path = input.unwrap_or_else( || {
        PathBuf::from( if fallback { "workdir" } else { "workdir/SampleHouse" })
    });
    let     mut files = Stash::New();
    if path.is_dir()
    {
        let     mut entries = path.read_dir().map_err( |e| e.to_string())?;
        entries.try_for_each( |entry| -> Result<(), String> {
            let     file = entry.map_err( |e| e.to_string())?.path();
            if file.extension().is_some_and( |ext| ext.eq_ignore_ascii_case( "e57"))
                && (!fallback || file.file_stem().is_some_and( |s| s.to_string_lossy().starts_with( "SampleHouse")))
            {
                files.Push( file);
            }
            Ok( ())
        })?;
        files.MutArr().QSort( |a, b| a < b);
    }
    else
    {
        files.Push( path);
    }
    if files.IsEmpty()
    {
        return Err( "No E57 files found".into());
    }
    let     start = Instant::now();
    let     mut total = 0u64;
    let     mut index = 0;
    while index < files.Size()
    {
        let     file = &files[index];
        total += u64::from( Load( file).map_err( |e| format!( "{} {e}", file.display()))?);
        index += 1;
    }
    println!( "{total} points across {} files in {:.3}s", files.Size(), start.elapsed().as_secs_f64());
    Ok( ())
}

//-------------------------------------------------------------------------------------------------
