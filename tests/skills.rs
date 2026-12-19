//! Unit tests for the live skills registry helpers: frontmatter parsing and
//! path validation (the traversal guard). The GitHub fetch itself is verified
//! live against a running server.

use scalarfx_mcp::skills::{join_path, parse_frontmatter, validate_name};

#[test]
fn frontmatter_parses_name_and_description() {
    let md = "---\nname: scalarfx-setup\ndescription: Connect an AI agent.\n---\n\n# body\n";
    let (name, description) = parse_frontmatter(md).unwrap();
    assert_eq!(name, "scalarfx-setup");
    assert_eq!(description, "Connect an AI agent.");
}

#[test]
fn frontmatter_strips_quotes_and_extra_fields() {
    let md = "---\nname: \"scalarfx-demo\"\ndescription: 'quoted'\nlicense: MIT\n---\n";
    let (name, description) = parse_frontmatter(md).unwrap();
    assert_eq!(name, "scalarfx-demo");
    assert_eq!(description, "quoted");
}

#[test]
fn frontmatter_missing_or_incomplete_is_none() {
    assert!(parse_frontmatter("# no frontmatter\n").is_none());
    assert!(parse_frontmatter("---\nname: only-name\n---\n").is_none());
    assert!(parse_frontmatter("---\ndescription: only-desc\n---\n").is_none());
}

#[test]
fn name_validation_accepts_slugs_only() {
    assert!(validate_name("scalarfx-setup").is_ok());
    assert!(validate_name("trade-journal2").is_ok());
    // Uppercase, separators, dots, empty — all rejected.
    assert!(validate_name("ScalarFx").is_err());
    assert!(validate_name("scalar/fx").is_err());
    assert!(validate_name("..").is_err());
    assert!(validate_name("").is_err());
    assert!(validate_name("scalar fx").is_err());
}

#[test]
fn join_path_builds_skill_md_and_reference_paths() {
    assert_eq!(
        join_path("scalarfx-market-analysis", None).unwrap(),
        "skills/scalarfx-market-analysis/SKILL.md"
    );
    assert_eq!(
        join_path("scalarfx-market-analysis", Some("references/indicators.md")).unwrap(),
        "skills/scalarfx-market-analysis/references/indicators.md"
    );
}

#[test]
fn join_path_rejects_traversal_and_absolute_paths() {
    assert!(join_path("scalarfx-setup", Some("../secret")).is_err());
    assert!(join_path("scalarfx-setup", Some("references/../../etc/passwd")).is_err());
    assert!(join_path("scalarfx-setup", Some("/etc/passwd")).is_err());
    assert!(join_path("scalarfx-setup", Some("")).is_err());
    assert!(join_path("scalarfx-setup", Some("a//b")).is_err());
    assert!(join_path("scalarfx-setup", Some("a\\b")).is_err());
    // Invalid skill name never reaches path building.
    assert!(join_path("../evil", None).is_err());
}
