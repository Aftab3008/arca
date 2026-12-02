use arca_core::{BlobKind, ContentDigest, PullProgress};
use indicatif::{HumanBytes, MultiProgress, ProgressBar, ProgressStyle};
use std::{
    collections::HashMap,
    io::{self, Write as _},
    time::{Duration, Instant},
};

const LOG_INTERVAL: Duration = Duration::from_secs(1);

pub(super) struct PullReporter {
    terminal: Option<MultiProgress>,
    active: HashMap<ContentDigest, BlobProgress>,
}

struct BlobProgress {
    label: String,
    size: u64,
    bar: Option<ProgressBar>,
    last_log: Instant,
}

impl PullReporter {
    pub(super) fn new() -> Self {
        let terminal = MultiProgress::new();
        Self {
            terminal: (!terminal.is_hidden()).then_some(terminal),
            active: HashMap::new(),
        }
    }

    pub(super) fn report(&mut self, event: PullProgress<'_>) {
        match event {
            PullProgress::Resolving => self.line("Resolving image manifest"),
            PullProgress::ManifestResolved { digest } => {
                self.line(&format!("Resolved manifest {digest}"));
            }
            PullProgress::BlobStarted { digest, kind, size } => self.start(digest, kind, size),
            PullProgress::BlobAdvanced { digest, downloaded } => self.advance(digest, downloaded),
            PullProgress::BlobVerified { digest } => self.verified(digest),
            PullProgress::Importing => self.line("Importing image into the local store"),
        }
    }

    fn start(&mut self, digest: &ContentDigest, kind: BlobKind, size: u64) {
        let kind = match kind {
            BlobKind::Config => "config",
            BlobKind::Layer => "layer",
        };
        let label = format!("{kind} sha256:{}", &digest.encoded()[..12]);
        let bar = self.terminal.as_ref().map(|terminal| {
            let style =
                ProgressStyle::with_template("{prefix} [{wide_bar}] {bytes}/{total_bytes} {msg}")
                    .expect("valid blob progress template")
                    .progress_chars("=>-");
            let bar = terminal.add(ProgressBar::new(size).with_style(style));
            bar.set_prefix(label.clone());
            bar.set_message("downloading");
            bar
        });
        if bar.is_none() {
            self.line(&format!("Downloading {label} ({})", HumanBytes(size)));
        }
        self.active.insert(
            digest.clone(),
            BlobProgress {
                label,
                size,
                bar,
                last_log: Instant::now(),
            },
        );
    }

    fn advance(&mut self, digest: &ContentDigest, downloaded: u64) {
        let Some(blob) = self.active.get_mut(digest) else {
            return;
        };
        if let Some(bar) = &blob.bar {
            bar.set_position(downloaded);
        } else if downloaded < blob.size && blob.last_log.elapsed() >= LOG_INTERVAL {
            blob.last_log = Instant::now();
            log(&format!(
                "Downloading {} ({}/{})",
                blob.label,
                HumanBytes(downloaded),
                HumanBytes(blob.size),
            ));
        }
    }

    fn verified(&mut self, digest: &ContentDigest) {
        let Some(blob) = self.active.remove(digest) else {
            return;
        };
        if let Some(bar) = blob.bar {
            bar.finish_and_clear();
        }
        // A log line stays in scrollback rather than in the redraw area.
        self.line(&format!(
            "Verified {} ({})",
            blob.label,
            HumanBytes(blob.size)
        ));
    }

    fn line(&self, message: &str) {
        if let Some(terminal) = &self.terminal {
            let _ = terminal.println(message);
        } else {
            log(message);
        }
    }
}

impl Drop for PullReporter {
    fn drop(&mut self) {
        for blob in self.active.values() {
            if let Some(bar) = &blob.bar {
                bar.abandon_with_message("incomplete");
            }
        }
    }
}

fn log(message: &str) {
    let _ = writeln!(io::stderr().lock(), "{message}");
}
