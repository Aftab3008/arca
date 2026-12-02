use oci_spec::image::{Digest, DigestAlgorithm};
use std::{fmt, str::FromStr};

/// An Arca content identifier using the initially supported SHA-256 algorithm.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContentDigest {
    value: Digest,
}

impl ContentDigest {
    /// Parses and validates an OCI SHA-256 content digest.
    ///
    /// # Errors
    ///
    /// Returns an error when the value is not a valid OCI digest or uses an
    /// algorithm other than SHA-256.
    pub fn parse(value: impl AsRef<str>) -> Result<Self, ContentDigestError> {
        let value = value.as_ref();
        let digest = Digest::from_str(value).map_err(|error| ContentDigestError::Invalid {
            value: value.to_owned(),
            reason: error.to_string(),
        })?;

        if digest.algorithm() != &DigestAlgorithm::Sha256 {
            return Err(ContentDigestError::UnsupportedAlgorithm {
                algorithm: digest.algorithm().to_string(),
            });
        }

        Ok(Self { value: digest })
    }

    #[must_use]
    pub fn algorithm(&self) -> &'static str {
        "sha256"
    }

    #[must_use]
    pub fn encoded(&self) -> &str {
        self.value.digest()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.value.as_ref()
    }

    pub(super) fn into_oci(self) -> Digest {
        self.value
    }
}

impl FromStr for ContentDigest {
    type Err = ContentDigestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl fmt::Display for ContentDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ContentDigestError {
    #[error("invalid content digest {value:?}: {reason}")]
    Invalid { value: String, reason: String },

    #[error("unsupported content digest algorithm {algorithm:?}; expected sha256")]
    UnsupportedAlgorithm { algorithm: String },
}
