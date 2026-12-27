//! On-disk strategies for the shared document model.

use serde::{Deserialize, Serialize};

use super::{
    format,
    model::{Diagnostic, ParsedFile},
    syntax, yaml,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentFormat {
    #[default]
    Dall,
    Yaml,
}

impl DocumentFormat {
    pub fn from_path(path: &str) -> Option<Self> {
        [Self::Dall, Self::Yaml]
            .into_iter()
            .find(|format| path.ends_with(format.suffix()))
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Dall => ".dall",
            Self::Yaml => ".dall.yml",
        }
    }

    pub(crate) fn parse(self, path: &str, bytes: &[u8]) -> Result<ParsedFile, Vec<Diagnostic>> {
        match self {
            Self::Dall => syntax::parse_file_bytes(path, bytes),
            Self::Yaml => yaml::parse(path, syntax::decode_source(path, bytes)?)
                .map_err(|diagnostic| vec![diagnostic]),
        }
    }

    pub(crate) fn serialize(self, file: &ParsedFile) -> Result<String, String> {
        match self {
            Self::Dall => format::serialize_file(file),
            Self::Yaml => yaml::serialize(file),
        }
    }
}
