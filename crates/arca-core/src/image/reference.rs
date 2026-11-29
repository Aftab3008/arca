const TRANSPORT_PREFIXES: [&str; 8] = [
    "containers-storage:",
    "docker-archive:",
    "oci-archive:",
    "docker://",
    "ostree:",
    "dir:",
    "oci:",
    "sif:",
];

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageReference {
    value: String,
}

impl ImageReference {
    /// Parses a registry image reference without a Skopeo transport prefix.
    ///
    /// Surrounding whitespace is removed. Detailed registry-reference
    /// validation is intentionally delegated to Skopeo.
    ///
    /// # Errors
    ///
    /// Returns an error when the reference is empty or starts with a Skopeo
    /// transport prefix.
    pub fn parse(value: impl Into<String>) -> Result<Self, ImageReferenceError> {
        let value = value.into();
        let value = value.trim();

        if value.is_empty() {
            return Err(ImageReferenceError::Empty);
        }

        if TRANSPORT_PREFIXES
            .iter()
            .any(|prefix| value.starts_with(prefix))
        {
            return Err(ImageReferenceError::TransportNotAllowed);
        }

        Ok(Self {
            value: value.to_owned(),
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ImageReferenceError {
    #[error("image reference cannot be empty")]
    Empty,

    #[error("image reference must not include a transport prefix")]
    TransportNotAllowed,
}
