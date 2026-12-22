use arca_core::{BlobKind, ContentDigest, PullProgress};
use indicatif::{HumanBytes, MultiProgress, ProgressBar, ProgressStyle};
use std::{
    collections::HashMap,
    env,
    io::{self, Write as _},
    sync::Mutex,
    time::{Duration, Instant},
};

const LOG_INTERVAL: Duration = Duration::from_secs(1);

pub(super) fn callback(quiet: bool) -> impl Fn(PullProgress<'_>) + Sync {
    let reporter = (!quiet).then(|| Mutex::new(PullReporter::new()));
    move |event| {
        if let Some(reporter) = &reporter {
            reporter
                .lock()
                .expect("pull reporter poisoned")
                .report(event);
        }
    }
}

struct PullReporter {
    terminal: Option<MultiProgress>,
    color: bool,
    active: HashMap<ContentDigest, BlobProgress>,
}

struct BlobProgress {
    label: String,
    size: u64,
    bar: Option<ProgressBar>,
    last_log: Instant,
}

impl PullReporter {
    fn new() -> Self {
        let terminal = MultiProgress::new();
        Self {
            terminal: (!terminal.is_hidden()).then_some(terminal),
            color: env::var_os("NO_COLOR").is_none(),
            active: HashMap::new(),
        }
    }

    fn report(&mut self, event: PullProgress<'_>) {
        match event {
            PullProgress::Resolving => self.line("Resolving", "image manifest"),
            PullProgress::ManifestResolved { digest } => {
                let manifest = if self.terminal.is_some() {
                    format!("manifest {digest:.19}")
                } else {
                    format!("manifest {digest}")
                };
                self.line("Resolved", &manifest);
            }
            PullProgress::BlobStarted { digest, kind, size } => self.start(digest, kind, size),
            PullProgress::BlobAdvanced { digest, downloaded } => self.advance(digest, downloaded),
            PullProgress::BlobVerified { digest } => self.verified(digest),
            PullProgress::Importing => self.line("Importing", "image into the local store"),
        }
    }

    fn start(&mut self, digest: &ContentDigest, kind: BlobKind, size: u64) {
        let kind = match kind {
            BlobKind::Config => "config",
            BlobKind::Layer => "layer",
        };
        let short = &digest.encoded()[..12];
        let (label, bar) = if let Some(terminal) = &self.terminal {
            let label = format!("{kind:<6}  {short}  {:>11}", HumanBytes(size).to_string());
            let style = ProgressStyle::with_template(
                "{msg}  {prefix}  [{bar:10}] {percent:>3}% {bytes_per_sec:>13}",
            )
            .expect("valid blob progress template")
            .progress_chars("=>-");
            let bar = terminal.add(
                ProgressBar::new(size)
                    .with_style(style)
                    .with_message(self.phase("Downloading"))
                    .with_prefix(label.clone()),
            );
            // Even a single-chunk blob should show a complete first frame.
            bar.force_draw();
            (label, Some(bar))
        } else {
            let label = format!("{kind} sha256:{short}");
            log(&format!("Downloading {label} ({})", HumanBytes(size)));
            (label, None)
        };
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
            // Keep the result in scrollback, outside the remaining bars' redraw area.
            self.line("Verified", &blob.label);
        } else {
            log(&format!(
                "Verified {} ({})",
                blob.label,
                HumanBytes(blob.size)
            ));
        }
    }

    fn line(&self, phase: &str, detail: &str) {
        if let Some(terminal) = &self.terminal {
            let _ = terminal.println(format!("{}  {detail}", self.phase(phase)));
        } else {
            log(&format!("{phase} {detail}"));
        }
    }

    fn phase(&self, phase: &str) -> String {
        if !self.color {
            return format!("{phase:>11}");
        }
        let color = match phase {
            "Resolved" | "Verified" => 32, // green
            "Incomplete" => 33,            // yellow
            _ => 36,                       // cyan
        };
        format!("\x1b[{color}m{phase:>11}\x1b[0m")
    }
}

impl Drop for PullReporter {
    fn drop(&mut self) {
        for blob in self.active.values() {
            if let Some(bar) = &blob.bar {
                bar.abandon_with_message(self.phase("Incomplete"));
            }
        }
    }
}

fn log(message: &str) {
    let _ = writeln!(io::stderr().lock(), "{message}");
}
