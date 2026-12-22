mod digest;
mod oci_layout;
mod policy;
mod reference;
mod registry;
mod registry_auth;
mod store;

pub use digest::{ContentDigest, ContentDigestError};
pub use oci_layout::{OciImageLayout, OciImageLayoutError};
pub use policy::PullPolicy;
pub use reference::{ImageReference, ImageReferenceError};
pub(crate) use registry::pull_to_oci;
pub use registry::{BlobKind, PullOptions, PullProgress, RegistryError};
pub use registry_auth::CredentialError;
pub use store::{ContentStore, ContentStoreError, StoredImage};

#[cfg(test)]
#[path = "../tests/digest_tests.rs"]
mod digest_tests;
#[cfg(test)]
#[path = "../tests/oci_layout_tests.rs"]
mod oci_layout_tests;
#[cfg(test)]
#[path = "../tests/reference_tests.rs"]
mod reference_tests;
#[cfg(test)]
#[path = "../tests/registry_tests.rs"]
mod registry_tests;
#[cfg(test)]
#[path = "../tests/store_tests.rs"]
mod store_tests;
