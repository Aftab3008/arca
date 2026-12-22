use super::{ContentDigest, ContentDigestError};

const SHA256: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn valid_sha256_digest_is_parsed() {
    let digest = ContentDigest::parse(format!("sha256:{SHA256}"))
        .expect("valid SHA-256 digest should be accepted");

    assert_eq!(digest.algorithm(), "sha256");
    assert_eq!(digest.encoded(), SHA256);
    assert_eq!(digest.to_string(), format!("sha256:{SHA256}"));
}

#[test]
fn malformed_digest_is_rejected() {
    let error = ContentDigest::parse("sha256:short").unwrap_err();

    assert!(matches!(error, ContentDigestError::Invalid { .. }));
}

#[test]
fn unsupported_digest_algorithm_is_rejected() {
    let sha512 = "a".repeat(128);
    let error = ContentDigest::parse(format!("sha512:{sha512}")).unwrap_err();

    assert_eq!(
        error,
        ContentDigestError::UnsupportedAlgorithm {
            algorithm: "sha512".to_owned(),
        }
    );
}
