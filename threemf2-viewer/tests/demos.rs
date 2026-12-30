//! The demo files that the page offers.

use pretty_assertions::assert_eq;
use threemf2::package::ThreemfPackage;

use std::fs::File;
use std::path::Path;

#[test]
fn test_demos_can_be_read() {
    let list = include_str!("../web/demos.json");
    // The values of the list have no escaped quotes
    let paths: Vec<_> = list
        .lines()
        .filter_map(|line| line.trim().strip_prefix("\"path\": \""))
        .map(|path| path.trim_end_matches('"'))
        .collect();
    assert_eq!(paths.len(), list.matches("\"name\"").count());
    assert!(!paths.is_empty());

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for path in paths {
        // The page is published without the files on Git LFS
        assert!(!path.contains("/lfs/"), "{path}");
        let file =
            File::open(workspace.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"));
        let package = ThreemfPackage::from_reader(file, true);
        assert!(package.is_ok(), "{path}: {:?}", package.err());
    }
}
