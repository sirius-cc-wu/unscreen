//! Host tests verifying persistent Android release signing configuration across
//! Gradle, GitHub Actions CI, APK verification script, and `.gitignore`.

use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("parent of unscreen-app")
        .parent()
        .expect("parent of crates")
        .to_path_buf()
}

fn read_repo_file(relative_path: &str) -> String {
    let path = repo_root().join(relative_path);
    assert!(path.exists(), "Expected file to exist at {:?}", path);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("Failed to read {:?}: {e}", path))
}

#[test]
fn test_build_gradle_persistent_release_signing_config() {
    let gradle = read_repo_file("android/app/build.gradle");

    for env_var in [
        "ANDROID_KEYSTORE_PATH",
        "ANDROID_KEYSTORE_PASSWORD",
        "ANDROID_KEY_ALIAS",
        "ANDROID_KEY_PASSWORD",
        "REQUIRE_RELEASE_SIGNING",
    ] {
        assert!(
            gradle.contains(env_var),
            "android/app/build.gradle must read environment variable {env_var}"
        );
    }

    assert!(
        gradle.contains("signingConfigs"),
        "android/app/build.gradle must declare signingConfigs"
    );
    assert!(
        gradle.contains("signingConfigs.release"),
        "android/app/build.gradle must select signingConfigs.release when configured"
    );
    assert!(
        gradle.contains("GradleException"),
        "android/app/build.gradle must fail closed with GradleException when required signing credentials or keystore file are missing"
    );
    assert!(
        gradle.contains(".isFile()"),
        "android/app/build.gradle must verify keystore is a regular file when release signing is configured"
    );
    assert!(
        gradle.contains("hasAnyReleaseSigning") && gradle.contains(".any"),
        "android/app/build.gradle must fail closed when only a partial subset of release signing credentials is set"
    );

    let has_unconditional_debug_signing = gradle
        .lines()
        .any(|line| line.trim() == "signingConfig signingConfigs.debug");
    assert!(
        !has_unconditional_debug_signing,
        "android/app/build.gradle must not unconditionally hardcode `signingConfig signingConfigs.debug` on release builds"
    );

    assert!(
        !gradle.contains("storeType \"JKS\"") && !gradle.contains("storeType 'JKS'"),
        "android/app/build.gradle must not hardcode storeType JKS so PKCS#12 and JKS both work on Java 17"
    );
}

#[test]
fn test_ci_workflow_release_signing_and_cleanup() {
    let workflow = read_repo_file(".github/workflows/ci.yml");

    let build_android_start = workflow
        .find("build-android:")
        .expect("ci.yml must define build-android job");
    let release_start = workflow[build_android_start..]
        .find("\n  release:")
        .map(|offset| build_android_start + offset)
        .unwrap_or(workflow.len());
    let build_android_job = &workflow[build_android_start..release_start];

    for required in [
        "secrets.ANDROID_KEYSTORE_BASE64",
        "secrets.ANDROID_KEYSTORE_PASSWORD",
        "secrets.ANDROID_KEY_ALIAS",
        "secrets.ANDROID_KEY_PASSWORD",
        "RUNNER_TEMP",
        "base64 -d",
        "ANDROID_KEYSTORE_PATH",
        "VERIFY_RELEASE_SIGNING",
        "REQUIRE_RELEASE_SIGNING",
        "refs/heads/main",
        "refs/tags/v",
        "GITHUB_ENV",
        "if: always()",
        "rm -f",
        "umask 077",
        "[ -s \"$RUNNER_TEMP/unscreen-release.p12\" ]",
    ] {
        assert!(
            build_android_job.contains(required),
            "ci.yml build-android job must contain `{required}`"
        );
    }

    assert_eq!(
        build_android_job
            .matches("REQUIRE_RELEASE_SIGNING:")
            .count(),
        1,
        "ci.yml build-android job must define REQUIRE_RELEASE_SIGNING once at the job env level"
    );
}

#[test]
fn test_verify_apk_checks_release_signing_certificate() {
    let script = read_repo_file("scripts/verify-apk.sh");

    assert!(
        script.contains("apksigner") && script.contains("verify --print-certs"),
        "scripts/verify-apk.sh must run `apksigner verify --print-certs`"
    );
    assert!(
        script.contains("VERIFY_RELEASE_SIGNING"),
        "scripts/verify-apk.sh must check VERIFY_RELEASE_SIGNING"
    );
    assert!(
        script.contains("CN=Android Debug"),
        "scripts/verify-apk.sh must reject CN=Android Debug certificates when release signing is required"
    );
}

#[test]
fn test_gitignore_excludes_keystore_files() {
    let gitignore = read_repo_file(".gitignore");
    let patterns: Vec<&str> = gitignore.lines().map(str::trim).collect();

    for pattern in ["*.p12", "*.jks", "*.keystore"] {
        assert!(
            patterns.contains(&pattern),
            ".gitignore must exclude `{pattern}`"
        );
    }
}
