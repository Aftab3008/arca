use super::{
    BlobKind, ContentDigest, ContentStore, ImageReference, OciImageLayout,
    registry::{PullOptions, PullProgress, pull_to_oci},
};
use oci_spec::image::{Arch, Os};
use sha2::{Digest as _, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const REPOSITORY: &str = "team/image";
const TAG: &str = "test";
const OCI: [&str; 3] = [
    "application/vnd.oci.image.manifest.v1+json",
    "application/vnd.oci.image.config.v1+json",
    "application/vnd.oci.image.layer.v1.tar+gzip",
];
const DOCKER: [&str; 3] = [
    "application/vnd.docker.distribution.manifest.v2+json",
    "application/vnd.docker.container.image.v1+json",
    "application/vnd.docker.image.rootfs.diff.tar.gzip",
];
const OCI_INDEX: &str = "application/vnd.oci.image.index.v1+json";
const BASIC_CREDENTIALS: &str = "cHVsbDpzZWNyZXQ="; // pull:secret
// Gzip-compressed empty tar (two 512-byte zero blocks).
const LAYER: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\x03\x63\x60\x18\x05\xa3\x60\x14\x8c\x54\x00\x00\x2e\xaf\xb5\xef\x00\x04\x00\x00";

#[tokio::test]
async fn tag_pull_preserves_raw_oci_manifest_and_imports_blobs() {
    let image = Image::new(OCI, LAYER.len());
    let registry = TestRegistry::start(image.routes(TAG), false);
    let root = tempfile::tempdir().unwrap();
    let reference = registry.reference(TAG);
    let destination = root.path().join("layout");
    let (send, events) = mpsc::channel();
    let layout = pull_to_oci(
        &reference,
        &destination,
        &options(root.path(), "{}"),
        &|event| {
            let update = match event {
                PullProgress::BlobStarted {
                    digest,
                    kind: BlobKind::Layer,
                    size,
                } if digest.as_str() == image.layer.digest => ("started", size),
                PullProgress::BlobAdvanced { digest, downloaded }
                    if digest.as_str() == image.layer.digest =>
                {
                    ("advanced", downloaded)
                }
                PullProgress::BlobVerified { digest } if digest.as_str() == image.layer.digest => {
                    ("verified", 0)
                }
                _ => return,
            };
            send.send(update).unwrap();
        },
    )
    .await
    .unwrap();

    let events: Vec<_> = events.try_iter().collect();
    assert_eq!(events.first(), Some(&("started", LAYER.len() as u64)));
    assert_eq!(events.last(), Some(&("verified", 0)));
    assert_eq!(events[events.len() - 2], ("advanced", LAYER.len() as u64));
    assert_eq!(layout.path(), destination);
    image.assert_layout(&layout);
    let store_path = root.path().join("store");
    let stored = ContentStore::new(&store_path)
        .import_layout(&reference, &layout)
        .unwrap();
    assert_eq!(stored.manifest_digest().as_str(), image.manifest.digest);
    image.assert_blobs(&store_path.join("blobs"));
}

#[tokio::test]
async fn pull_overlaps_distinct_blob_requests() {
    let image = Image::new(OCI, LAYER.len());
    let (report, overlap) = mpsc::channel();
    let registry = TestRegistry::start_with_blob_gate(image.routes(TAG), false, Some(report));
    let root = tempfile::tempdir().unwrap();
    let layout = pull_to_oci(
        &registry.reference(TAG),
        &root.path().join("layout"),
        &options(root.path(), "{}"),
        &|_| {},
    )
    .await
    .unwrap();

    assert!(
        overlap.try_recv().is_ok(),
        "no second blob GET before the first response"
    );
    image.assert_layout(&layout);
}

#[tokio::test]
async fn basic_auth_pull_preserves_raw_docker_schema2_manifest() {
    let image = Image::new(DOCKER, LAYER.len());
    let registry = TestRegistry::start(image.routes(TAG), true);
    let root = tempfile::tempdir().unwrap();
    let auth = format!(
        r#"{{"auths":{{"{}/{REPOSITORY}":{{"auth":"{BASIC_CREDENTIALS}"}}}}}}"#,
        registry.address
    );
    let layout = pull_to_oci(
        &registry.reference(TAG),
        &root.path().join("layout"),
        &options(root.path(), &auth),
        &|_| {},
    )
    .await
    .unwrap();

    image.assert_layout(&layout);
}

#[tokio::test]
async fn digest_pinned_index_selects_the_host_manifest() {
    let image = Image::new(OCI, LAYER.len());
    let decoy = Blob::new(OCI[0], [image.manifest.body.as_slice(), b" "].concat());
    let host_arch = Arch::default().to_string();
    let other_arch = if host_arch == "arm64" {
        "amd64"
    } else {
        "arm64"
    };
    let platform_entry = |manifest: &Blob, arch: &str| {
        format!(
            r#"{{{},"platform":{{"architecture":"{arch}","os":"{}"}}}}"#,
            manifest.descriptor_fields(manifest.body.len()),
            Os::default()
        )
    };
    let index = Blob::new(
        OCI_INDEX,
        format!(
            r#"{{"schemaVersion":2,"mediaType":"{OCI_INDEX}","manifests":[{},{}]}}"#,
            platform_entry(&decoy, other_arch),
            platform_entry(&image.manifest, &host_arch)
        ),
    );
    let registry = TestRegistry::start(
        image
            .routes(&image.manifest.digest)
            .into_iter()
            .chain([index.route("manifests", &index.digest)]),
        false,
    );
    let root = tempfile::tempdir().unwrap();
    let layout = pull_to_oci(
        &registry.reference(&index.digest),
        &root.path().join("layout"),
        &options(root.path(), "{}"),
        &|_| {},
    )
    .await
    .unwrap();

    image.assert_layout(&layout);
    let decoy_path = registry_path("manifests", &decoy.digest);
    assert!(!registry.requests.try_iter().any(|path| path == decoy_path));
}

#[tokio::test]
async fn bad_layer_digest_or_size_does_not_publish_a_layout() {
    let mut corrupt = LAYER.to_vec();
    corrupt[0] ^= 1;
    for (body, declared_size, case) in [
        (corrupt.as_slice(), LAYER.len(), "same size, wrong digest"),
        (LAYER, LAYER.len() + 1, "correct digest, short body"),
    ] {
        let image = Image::new(OCI, declared_size);
        let [manifest, config, mut layer] = image.routes(TAG);
        layer.1.body = body.to_vec();
        let registry = TestRegistry::start([manifest, config, layer], false);
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("layout");
        let (verified, confirmations) = mpsc::channel();
        let result = pull_to_oci(
            &registry.reference(TAG),
            &destination,
            &options(root.path(), "{}"),
            &|event| {
                if let PullProgress::BlobVerified { digest } = event {
                    verified.send(digest.to_string()).unwrap();
                }
            },
        )
        .await;
        assert!(
            !confirmations
                .try_iter()
                .any(|digest| digest == image.layer.digest)
        );

        let layer_path = registry_path("blobs", &image.layer.digest);
        assert!(
            registry.requests.try_iter().any(|path| path == layer_path),
            "layer endpoint was not reached: {result:?}"
        );
        assert!(result.is_err(), "pull accepted {case}");
        assert!(
            !destination.join("index.json").exists(),
            "pull published {case}"
        );
    }
}

fn options(root: &Path, auth: &str) -> PullOptions {
    let auth_file = root.join("auth.json");
    fs::write(&auth_file, auth).unwrap();
    PullOptions {
        auth_file: Some(auth_file),
        plain_http: true,
    }
}

fn digest(body: &[u8]) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(body)))
}

fn registry_path(kind: &str, selector: &str) -> String {
    format!("/v2/{REPOSITORY}/{kind}/{selector}")
}

#[derive(Clone)]
struct Blob {
    media_type: &'static str,
    digest: String,
    body: Vec<u8>,
}

impl Blob {
    fn new(media_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        let body = body.into();
        Self {
            media_type,
            digest: digest(&body),
            body,
        }
    }

    fn descriptor_fields(&self, size: usize) -> String {
        format!(
            r#""mediaType":"{}","digest":"{}","size":{size}"#,
            self.media_type, self.digest
        )
    }

    fn route(&self, kind: &str, selector: &str) -> (String, Self) {
        (registry_path(kind, selector), self.clone())
    }
}

struct Image {
    manifest: Blob,
    config: Blob,
    layer: Blob,
}

impl Image {
    fn new([manifest_type, config_type, layer_type]: [&'static str; 3], layer_size: usize) -> Self {
        let config = Blob::new(
            config_type,
            format!(
                r#"{{"architecture":"{}","os":"{}","rootfs":{{"type":"layers","diff_ids":["{}"]}}}}"#,
                Arch::default(),
                Os::default(),
                digest(&[0; 1024])
            ),
        );
        let layer = Blob::new(layer_type, LAYER);
        // Deliberate whitespace and key order make reserialization detectable.
        let manifest = Blob::new(
            manifest_type,
            format!(
                "{{\n  \"mediaType\": \"{manifest_type}\",\n  \"schemaVersion\": 2,\n  \"config\": {{{}}},\n  \"layers\": [{{{}}}]\n}}\n",
                config.descriptor_fields(config.body.len()),
                layer.descriptor_fields(layer_size)
            ),
        );
        Self {
            manifest,
            config,
            layer,
        }
    }

    fn routes(&self, selector: &str) -> [(String, Blob); 3] {
        [
            self.manifest.route("manifests", selector),
            self.config.route("blobs", &self.config.digest),
            self.layer.route("blobs", &self.layer.digest),
        ]
    }

    fn assert_layout(&self, layout: &OciImageLayout) {
        let expected = ContentDigest::parse(&self.manifest.digest).unwrap();
        assert_eq!(layout.manifest_digests(), &[expected]);
        self.assert_blobs(&layout.blobs_dir());
    }

    fn assert_blobs(&self, blobs: &Path) {
        for blob in [&self.manifest, &self.config, &self.layer] {
            let (algorithm, hash) = blob.digest.split_once(':').unwrap();
            let path = blobs.join(algorithm).join(hash);
            assert_eq!(
                fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
                blob.body
            );
        }
    }
}

struct TestRegistry {
    address: SocketAddr,
    requests: Receiver<String>,
    shutdown: Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl TestRegistry {
    fn start(routes: impl IntoIterator<Item = (String, Blob)>, basic_auth: bool) -> Self {
        Self::start_with_blob_gate(routes, basic_auth, None)
    }

    fn start_with_blob_gate(
        routes: impl IntoIterator<Item = (String, Blob)>,
        basic_auth: bool,
        overlap: Option<Sender<()>>,
    ) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let routes = routes.into_iter().collect();
        let (record, requests) = mpsc::channel();
        let (shutdown, stop) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut gate = BlobGate {
                overlap,
                held: None,
            };
            while let Err(mpsc::TryRecvError::Empty) = stop.try_recv() {
                gate.release_if_expired();
                match listener.accept() {
                    Ok((stream, _)) => {
                        // The client may cancel in-flight requests after a failed pull.
                        let _ = serve(stream, &routes, basic_auth, &record, &mut gate);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("loopback accept failed: {error}"),
                }
            }
        });
        Self {
            address,
            requests,
            shutdown,
            worker: Some(worker),
        }
    }

    fn reference(&self, selector: &str) -> ImageReference {
        let separator = if selector.starts_with("sha256:") {
            '@'
        } else {
            ':'
        };
        ImageReference::parse(format!(
            "{}/{REPOSITORY}{separator}{selector}",
            self.address
        ))
        .unwrap()
    }
}

impl Drop for TestRegistry {
    fn drop(&mut self) {
        let _ = self.shutdown.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// Hold one blob response without blocking the listener from accepting the next request.
struct BlobGate<'a> {
    overlap: Option<Sender<()>>,
    held: Option<(Instant, TcpStream, &'a Blob)>,
}

impl<'a> BlobGate<'a> {
    fn release_if_expired(&mut self) {
        if let Some((_, stream, blob)) = self
            .held
            .take_if(|(deadline, _, _)| Instant::now() >= *deadline)
        {
            self.overlap = None;
            let _ = respond_blob(stream, blob, "GET");
        }
    }

    fn respond(&mut self, stream: TcpStream, blob: &'a Blob) -> io::Result<()> {
        self.release_if_expired();
        if let Some((_, first_stream, first_blob)) = self.held.take() {
            // A retry of the same blob is not evidence of parallel downloads.
            if let Some(report) = self
                .overlap
                .take()
                .filter(|_| first_blob.digest != blob.digest)
            {
                let _ = report.send(());
            }
            let _ = respond_blob(first_stream, first_blob, "GET");
        } else if self.overlap.is_some() {
            // A sequential pull may finish after this deadline, but won't report overlap.
            self.held = Some((Instant::now() + Duration::from_secs(2), stream, blob));
            return Ok(());
        }
        respond_blob(stream, blob, "GET")
    }
}

fn serve<'a>(
    mut stream: TcpStream,
    routes: &'a HashMap<String, Blob>,
    basic_auth: bool,
    record: &Sender<String>,
    gate: &mut BlobGate<'a>,
) -> io::Result<()> {
    let timeout = Some(Duration::from_secs(2));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let mut lines = BufReader::new(&mut stream).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    let mut fields = request.split_whitespace();
    let (Some(method @ ("GET" | "HEAD")), Some(path)) = (fields.next(), fields.next()) else {
        return Ok(());
    };
    let mut authorized = !basic_auth;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((_, value)) = line
            .split_once(':')
            .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        {
            authorized |= value.trim().strip_prefix("Basic ") == Some(BASIC_CREDENTIALS);
        }
    }

    let (status, headers, body): (_, _, &[u8]) = match (authorized, path) {
        (false, _) => (
            "401 Unauthorized",
            "WWW-Authenticate: Basic realm=\"test registry\"\r\n",
            b"",
        ),
        (true, "/v2/") => ("200 OK", "Content-Type: application/json\r\n", b"{}"),
        (true, _) => {
            let _ = record.send(path.to_owned());
            if let Some(blob) = routes.get(path) {
                if method == "GET" && path.contains("/blobs/") {
                    return gate.respond(stream, blob);
                }
                return respond_blob(stream, blob, method);
            }
            ("404 Not Found", "", &[])
        }
    };
    respond(stream, method, status, headers, body)
}

fn respond_blob(stream: TcpStream, blob: &Blob, method: &str) -> io::Result<()> {
    let Blob {
        media_type,
        digest,
        body,
    } = blob;
    let headers = format!("Content-Type: {media_type}\r\nDocker-Content-Digest: {digest}\r\n");
    respond(stream, method, "200 OK", &headers, body)
}

fn respond(
    mut stream: TcpStream,
    method: &str,
    status: &str,
    headers: &str,
    body: &[u8],
) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nConnection: close\r\nDocker-Distribution-Api-Version: registry/2.0\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    )?;
    if method == "GET" {
        stream.write_all(body)?;
    }
    Ok(())
}
