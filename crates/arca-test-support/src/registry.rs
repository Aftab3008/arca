//! Small loopback registry and image fixtures shared by unit and end-to-end tests.

use oci_spec::image::{Arch, Os};
use sha2::{Digest as _, Sha256};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub const REPOSITORY: &str = "team/image";
pub const OCI: [&str; 3] = [
    "application/vnd.oci.image.manifest.v1+json",
    "application/vnd.oci.image.config.v1+json",
    "application/vnd.oci.image.layer.v1.tar+gzip",
];
pub const BASIC_CREDENTIALS: &str = "cHVsbDpzZWNyZXQ="; // pull:secret
// Gzip-compressed empty tar (two 512-byte zero blocks).
pub const LAYER: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\x03\x63\x60\x18\x05\xa3\x60\x14\x8c\x54\x00\x00\x2e\xaf\xb5\xef\x00\x04\x00\x00";

fn digest(body: &[u8]) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(body)))
}

#[must_use]
pub fn registry_path(kind: &str, selector: &str) -> String {
    format!("/v2/{REPOSITORY}/{kind}/{selector}")
}

#[derive(Clone)]
pub struct Blob {
    pub media_type: &'static str,
    pub digest: String,
    pub body: Vec<u8>,
}

impl Blob {
    #[must_use]
    pub fn new(media_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        let body = body.into();
        Self {
            media_type,
            digest: digest(&body),
            body,
        }
    }

    #[must_use]
    pub fn descriptor_fields(&self, size: usize) -> String {
        format!(
            r#""mediaType":"{}","digest":"{}","size":{size}"#,
            self.media_type, self.digest
        )
    }

    #[must_use]
    pub fn route(&self, kind: &str, selector: &str) -> (String, Self) {
        (registry_path(kind, selector), self.clone())
    }
}

pub struct Image {
    pub manifest: Blob,
    pub config: Blob,
    pub layer: Blob,
}

impl Image {
    #[must_use]
    pub fn new(
        [manifest_type, config_type, layer_type]: [&'static str; 3],
        layer_size: usize,
    ) -> Self {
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

    #[must_use]
    pub fn routes(&self, selector: &str) -> [(String, Blob); 3] {
        [
            self.manifest.route("manifests", selector),
            self.config.route("blobs", &self.config.digest),
            self.layer.route("blobs", &self.layer.digest),
        ]
    }
}

pub struct TestRegistry {
    pub address: SocketAddr,
    pub requests: Receiver<String>,
    shutdown: Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl TestRegistry {
    pub fn start(routes: impl IntoIterator<Item = (String, Blob)>, basic_auth: bool) -> Self {
        Self::start_with_blob_gate(routes, basic_auth, None)
    }

    /// # Panics
    /// Panics if a loopback socket cannot be configured.
    pub fn start_with_blob_gate(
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

    #[must_use]
    pub fn reference(&self, selector: &str) -> String {
        let separator = if selector.starts_with("sha256:") {
            '@'
        } else {
            ':'
        };
        format!("{}/{REPOSITORY}{separator}{selector}", self.address)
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
