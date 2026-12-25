use chillmelon_core::{ApprovalStatus, CatalogueMod, CatalogueVersion, parse_mod_catalogue};

#[test]
fn parses_catalogue_fields_used_for_browsing_and_identification() {
  let catalogue = parse_mod_catalogue(include_str!("fixtures/catalogue-valid.json")).unwrap();

  assert_eq!(catalogue.len(), 1);
  assert_eq!(
    catalogue[0],
    CatalogueMod {
      id: 42,
      name: Some("Synthetic Example Mod".to_owned()),
      upload_date: Some("2026-01-02T03:04:05Z".to_owned()),
      category: "Utilities".to_owned(),
      aliases: vec!["Example Alias".to_owned()],
      versions: vec![CatalogueVersion {
        id: 7,
        name: "Synthetic Example Mod".to_owned(),
        mod_version: "1.2.3".to_owned(),
        mod_type: "Mod".to_owned(),
        file_name: Some("ExampleMod.dll".to_owned()),
        author: "Example Author".to_owned(),
        description: "Synthetic fixture only.".to_owned(),
        download_link: "https://example.invalid/download".to_owned(),
        source_link: "https://example.invalid/source".to_owned(),
        changelog: Some("Synthetic change note.".to_owned()),
        hash: Some("opaque-synthetic-hash".to_owned()),
        update_date: Some("2026-01-02T03:04:05Z".to_owned()),
        chillout_vr_version: Some("2026.1".to_owned()),
        loader_version: Some("0.6.0".to_owned()),
        game_version: serde_json::json!("synthetic-game-version"),
        approval_status: ApprovalStatus::Good,
      }],
    }
  );
}

#[test]
fn accepts_missing_optional_and_unknown_fields() {
  let catalogue =
    parse_mod_catalogue(include_str!("fixtures/catalogue-optional-unknown.json")).unwrap();

  assert_eq!(catalogue.len(), 1);
  assert_eq!(catalogue[0].name, None);
  assert_eq!(catalogue[0].upload_date, None);
  assert_eq!(catalogue[0].versions[0].hash, None);
  assert_eq!(catalogue[0].versions[0].update_date, None);
  assert_eq!(catalogue[0].versions[0].chillout_vr_version, None);
  assert_eq!(catalogue[0].versions[0].loader_version, None);
  assert_eq!(catalogue[0].versions[0].file_name, None);
  assert_eq!(catalogue[0].versions[0].changelog, None);
  assert_eq!(
    catalogue[0].versions[0].game_version,
    serde_json::json!({"synthetic": "game-version"})
  );
  assert_eq!(
    catalogue[0].versions[0].approval_status,
    ApprovalStatus::Broken
  );
  assert_eq!(
    catalogue[0].versions[1].approval_status,
    ApprovalStatus::Retired
  );
}

#[test]
fn treats_missing_and_null_approval_status_as_missing() {
  let catalogue = parse_mod_catalogue(
    r#"[{
      "_id": 42,
      "category": "Utilities",
      "aliases": [],
      "versions": [{
        "_version": 7,
        "name": "Synthetic Example Mod",
        "modVersion": "1.2.3",
        "modType": "Mod",
        "author": "Example Author",
        "description": "Synthetic fixture only.",
        "downloadLink": "https://example.invalid/download",
        "sourceLink": "https://example.invalid/source",
        "changelog": null
      }, {
        "_version": 8,
        "name": "Synthetic Example Mod",
        "modVersion": "1.2.2",
        "modType": "Mod",
        "author": "Example Author",
        "description": "Synthetic fixture only.",
        "downloadLink": "https://example.invalid/download",
        "sourceLink": "https://example.invalid/source",
        "changelog": null,
        "approvalStatus": null
      }]
    }]"#,
  )
  .unwrap();

  assert_eq!(
    catalogue[0].versions[0].approval_status,
    ApprovalStatus::Missing
  );
  assert_eq!(catalogue[0].versions[0].file_name, None);
  assert_eq!(catalogue[0].versions[0].changelog, None);
  assert_eq!(
    catalogue[0].versions[1].approval_status,
    ApprovalStatus::Missing
  );
}

#[test]
fn preserves_unrecognised_numeric_approval_status_as_unknown() {
  let catalogue = parse_mod_catalogue(
    r#"[{
      "_id": 42,
      "category": "Utilities",
      "aliases": [],
      "versions": [{
        "_version": 7,
        "name": "Synthetic Example Mod",
        "author": "Example Author",
        "description": "Synthetic fixture only.",
        "approvalStatus": 91,
        "modType": "Mod",
        "fileName": "ExampleMod.dll",
        "modVersion": "1.2.3",
        "sourceLink": "https://example.invalid/source",
        "downloadLink": "https://example.invalid/download",
        "changelog": "Synthetic change note."
      }]
    }]"#,
  )
  .unwrap();

  assert_eq!(
    catalogue[0].versions[0].approval_status,
    ApprovalStatus::Unknown(91)
  );
}

#[test]
fn reports_malformed_json_and_missing_required_fields() {
  let syntax_error = parse_mod_catalogue("[");
  assert!(
    syntax_error
      .unwrap_err()
      .to_string()
      .contains("invalid catalogue response")
  );

  let missing_field = parse_mod_catalogue(
    r#"[{
      "_id": 42,
      "aliases": [],
      "versions": []
    }]"#,
  );
  assert!(
    missing_field
      .unwrap_err()
      .to_string()
      .contains("missing field `category`")
  );
}

#[test]
fn rejects_positional_catalogue_and_version_entries() {
  let positional_entry = r#"[[42,null,null,"Utilities",[],[]]]"#;
  let positional_version = r#"[{
    "_id": 42, "category": "Utilities", "aliases": [],
    "versions": [[7,"Example","1.0.0","Mod",null,"Author","Description",
                  "https://example.invalid","https://example.invalid"]]
  }]"#;
  assert!(parse_mod_catalogue(positional_entry).is_err());
  assert!(parse_mod_catalogue(positional_version).is_err());
}
