use oci_client::Reference;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageReference {
    value: String,
    registry_reference: Reference,
}

impl ImageReference {
    /// Parses a registry image reference, preserving the trimmed input as the local name.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed references or non-registry transports.
    pub fn parse(value: impl Into<String>) -> Result<Self, ImageReferenceError> {
        let value = value.into();
        let value = value.trim();

        if value.is_empty() {
            return Err(ImageReferenceError::Empty);
        }

        Ok(Self {
            value: value.to_owned(),
            registry_reference: value.parse()?,
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }

    pub(super) const fn registry_reference(&self) -> &Reference {
        &self.registry_reference
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ImageReferenceError {
    #[error("image reference cannot be empty")]
    Empty,

    #[error("invalid registry image reference: {0}")]
    Invalid(#[from] oci_client::ParseError),
}
