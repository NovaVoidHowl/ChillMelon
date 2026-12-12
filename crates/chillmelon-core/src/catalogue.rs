use std::error::Error;
use std::fmt;

use serde::Deserialize;

/// One mod entry from the CVR Modding Group catalogue.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct CatalogueMod {
  #[serde(rename = "_id")]
  pub id: i64,
  #[serde(default)]
  pub name: Option<String>,
  #[serde(default, rename = "uploadDate")]
  pub upload_date: Option<String>,
  pub category: String,
  pub aliases: Vec<String>,
  pub versions: Vec<CatalogueVersion>,
}

/// One published version of a catalogue mod.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct CatalogueVersion {
  #[serde(rename = "_version")]
  pub id: i64,
  pub name: String,
  #[serde(rename = "modVersion")]
  pub mod_version: String,
  #[serde(rename = "modType")]
  pub mod_type: String,
  #[serde(default, rename = "fileName")]
  pub file_name: Option<String>,
  pub author: String,
  pub description: String,
  #[serde(rename = "downloadLink")]
  pub download_link: String,
  #[serde(rename = "sourceLink")]
  pub source_link: String,
  #[serde(default)]
  pub changelog: Option<String>,
  #[serde(default)]
  pub hash: Option<String>,
  #[serde(default, rename = "updateDate")]
  pub update_date: Option<String>,
  #[serde(default, rename = "ChilloutVRVersion")]
  pub chillout_vr_version: Option<String>,
  #[serde(default, rename = "loaderVersion")]
  pub loader_version: Option<String>,
  #[serde(default, rename = "gameVersion")]
  pub game_version: serde_json::Value,
  #[serde(default, rename = "approvalStatus")]
  pub approval_status: ApprovalStatus,
}

/// A maintained-client interpretation of a catalogue approval status.
///
/// Recognised values do not prove that a mod is authentic or safe.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ApprovalStatus {
  Good,
  Broken,
  Retired,
  #[default]
  Missing,
  Unknown(i64),
}

impl<'de> Deserialize<'de> for ApprovalStatus {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: serde::Deserializer<'de>,
  {
    let value = Option::<i64>::deserialize(deserializer)?;
    Ok(match value {
      None => Self::Missing,
      Some(1) => Self::Good,
      Some(2) => Self::Broken,
      Some(3) => Self::Retired,
      Some(value) => Self::Unknown(value),
    })
  }
}

/// An error parsing or validating a catalogue response.
#[derive(Debug)]
pub struct CatalogueParseError(serde_json::Error);

impl fmt::Display for CatalogueParseError {
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(formatter, "invalid catalogue response: {}", self.0)
  }
}

impl Error for CatalogueParseError {
  fn source(&self) -> Option<&(dyn Error + 'static)> {
    Some(&self.0)
  }
}

/// Parse a catalogue response without fetching, caching, or otherwise changing data.
pub fn parse_mod_catalogue(input: &str) -> Result<Vec<CatalogueMod>, CatalogueParseError> {
  serde_json::from_str(input).map_err(CatalogueParseError)
}
