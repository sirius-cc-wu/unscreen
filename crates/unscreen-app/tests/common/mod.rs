use std::fs;
use std::path::PathBuf;

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("parent of unscreen-app")
        .parent()
        .expect("parent of crates")
        .to_path_buf()
}

pub fn read_repo_file(relative_path: &str) -> String {
    let path = repo_root().join(relative_path);
    assert!(path.exists(), "Expected file to exist at {:?}", path);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}
