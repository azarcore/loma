//! Remote access through the household's own Tailscale network: the Hub
//! joins it and serves itself at `https://loma-hub.<tailnet>.ts.net`.

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde::Deserialize;

use crate::api::AppState;
use crate::page::escape;

/// Where remote access stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TsStatus {
    /// Not turned on yet.
    Off,
    /// Waiting for the person to sign in at this link.
    NeedsLogin(String),
    /// Signed in, but HTTPS certificates aren't turned on for their network.
    NoHttps { dns_name: String },
    /// Reachable at this https address.
    Ready { url: String },
}

/// What the Hub needs from Tailscale (the real one runs the `tailscale` CLI).
pub trait Tailscale: Send + Sync {
    fn status(&self) -> Result<TsStatus, String>;
    /// Start joining: afterwards `status` gives the sign-in link.
    fn up(&self) -> Result<(), String>;
    /// Serve the Hub over https at its Tailscale address.
    fn serve(&self) -> Result<(), String>;
}

#[derive(Deserialize)]
struct RawSelf {
    #[serde(rename = "DNSName", default)]
    dns_name: String,
}

#[derive(Deserialize)]
struct RawStatus {
    #[serde(rename = "BackendState", default)]
    backend: String,
    #[serde(rename = "AuthURL", default)]
    auth_url: String,
    #[serde(rename = "Self")]
    me: Option<RawSelf>,
    #[serde(rename = "CertDomains", default)]
    cert_domains: Option<Vec<String>>,
}

/// Read `tailscale status --json`.
pub fn parse_status(json: &str) -> TsStatus {
    let Ok(s) = serde_json::from_str::<RawStatus>(json) else {
        return TsStatus::Off;
    };
    if !s.auth_url.is_empty() {
        return TsStatus::NeedsLogin(s.auth_url);
    }
    if s.backend != "Running" {
        return TsStatus::Off;
    }
    let dns_name =
        s.me.map(|m| m.dns_name.trim_end_matches('.').to_string())
            .unwrap_or_default();
    if dns_name.is_empty() {
        return TsStatus::Off;
    }
    match s.cert_domains {
        Some(d) if !d.is_empty() => TsStatus::Ready {
            url: format!("https://{dns_name}"),
        },
        _ => TsStatus::NoHttps { dns_name },
    }
}

/// The `tailscale` command, talking to the container's own tailscaled.
pub struct Cli {
    pub socket: String,
    pub port: u16,
}

impl Cli {
    fn run(&self, args: &[&str]) -> Result<String, String> {
        let out = Command::new("tailscale")
            .arg(format!("--socket={}", self.socket))
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        }
    }
}

impl Tailscale for Cli {
    fn status(&self) -> Result<TsStatus, String> {
        // `status` exits non-zero while logged out but still prints the JSON
        let out = Command::new("tailscale")
            .arg(format!("--socket={}", self.socket))
            .args(["status", "--json"])
            .output()
            .map_err(|e| e.to_string())?;
        Ok(parse_status(&String::from_utf8_lossy(&out.stdout)))
    }

    fn up(&self) -> Result<(), String> {
        // returns at once; the sign-in link then shows in `status`
        let _ = self.run(&["up", "--hostname=loma-hub", "--timeout=3s"]);
        Ok(())
    }

    fn serve(&self) -> Result<(), String> {
        let target = format!("http://127.0.0.1:{}", self.port);
        self.run(&["serve", "--bg", "--https=443", &target])
            .map(|_| ())
    }
}

/// Bring the Hub's https address up to date (and serve it once it's ready).
pub fn refresh(ts: &dyn Tailscale, s: &AppState) -> TsStatus {
    let status = ts.status().unwrap_or(TsStatus::Off);
    let url = match &status {
        TsStatus::Ready { url } => Some(url.clone()),
        _ => None,
    };
    if url.is_some()
        && !s.served.swap(true, Ordering::SeqCst)
        && let Err(e) = ts.serve()
    {
        eprintln!("tailscale serve: {e}");
        s.served.store(false, Ordering::SeqCst);
    }
    if let Ok(mut r) = s.remote.write() {
        *r = url;
    }
    status
}

/// The "Remote access" part of the Hub page for `status`.
pub fn block(status: &TsStatus) -> String {
    match status {
        TsStatus::Off => "<p>Check on your garden and home from anywhere, through Tailscale, a free \
             private network for your own devices.</p>\
             <form method=\"post\" action=\"/remote/on\"><button>Turn on remote access</button></form>"
            .into(),
        TsStatus::NeedsLogin(link) => format!(
            "<p>Sign in to Tailscale (or make a free account), then come back to this page.</p>\
             <p><a class=\"button\" href=\"{}\" target=\"_blank\" rel=\"noopener\">Sign in to Tailscale</a></p>",
            escape(link)
        ),
        TsStatus::NoHttps { dns_name } => format!(
            "<p>Signed in as <b>{}</b>. One more step: in Tailscale, turn on HTTPS certificates so \
             Loma can reach the Hub securely.</p>\
             <p><a class=\"button\" href=\"https://login.tailscale.com/admin/dns\" target=\"_blank\" \
             rel=\"noopener\">Turn on HTTPS certificates</a> \
             <a href=\"/#remote\">Check again</a></p>",
            escape(dns_name)
        ),
        TsStatus::Ready { url } => format!(
            "<p>On. Loma reaches this Hub at <b>{}</b>, at home and away. On your phone, keep the \
             Tailscale app on and signed in to the same account.</p>",
            escape(url)
        ),
    }
}

/// `s` with remote access through `ts`.
pub fn with_tailscale(mut s: AppState, ts: Arc<dyn Tailscale>) -> AppState {
    let for_block = ts.clone();
    s.remote_block = Arc::new(move |s: &AppState| block(&refresh(&*for_block, s)));
    s.tailscale = Some(ts);
    s
}
