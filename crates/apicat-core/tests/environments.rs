//! Environment management tests: create, rename, delete.

use std::path::PathBuf;

use apicat_core::collection::{
    create_environment, delete_environment, load_collection, rename_environment,
};

fn temp_collection() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("apicat-env-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("environments")).unwrap();
    std::fs::write(
        dir.join("bruno.json"),
        r#"{ "version": "1", "name": "Envs", "type": "collection" }"#,
    )
    .unwrap();
    dir
}

#[test]
fn creates_renames_and_deletes_environments() {
    let dir = temp_collection();

    // create
    let path = create_environment(&dir, "Local Dev").unwrap();
    assert!(path.is_file(), "the env file exists");
    assert_eq!(path.file_name().unwrap().to_str(), Some("Local Dev.bru"));
    let collection = load_collection(&dir).unwrap();
    assert_eq!(collection.environments.len(), 1);
    assert_eq!(collection.environments[0].name, "Local Dev");

    // duplicate create is rejected
    assert!(create_environment(&dir, "Local Dev").is_err());

    // rename keeps the vars and changes the file
    rename_environment(&path, "Staging").unwrap();
    assert!(!path.exists(), "the old file is gone");
    let collection = load_collection(&dir).unwrap();
    assert_eq!(collection.environments.len(), 1);
    assert_eq!(collection.environments[0].name, "Staging");

    // delete
    let renamed = dir.join("environments").join("Staging.bru");
    delete_environment(&renamed).unwrap();
    let collection = load_collection(&dir).unwrap();
    assert!(collection.environments.is_empty());

    // invalid names are rejected
    assert!(create_environment(&dir, "").is_err());
    assert!(create_environment(&dir, "a/b").is_err());
    assert!(create_environment(&dir, "..").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
