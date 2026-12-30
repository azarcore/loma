//! Remote access: Tailscale's state on the Hub page and in Loma's address.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use loma_hub::api::{AppState, router};
use loma_hub::store::Store;
use loma_hub::tailscale::{Tailscale, TsStatus, parse_status, refresh, with_tailscale};
use tower::ServiceExt;

#[derive(Default)]
struct Fake {
    status: Mutex<Option<TsStatus>>,
    ups: AtomicUsize,
    serves: AtomicUsize,
}

impl Tailscale for Fake {
    fn status(&self) -> Result<TsStatus, String> {
        Ok(self.status.lock().unwrap().clone().unwrap_or(TsStatus::Off))
    }
    fn up(&self) -> Result<(), String> {
        self.ups.fetch_add(1, Ordering::SeqCst);
        *self.status.lock().unwrap() = Some(TsStatus::NeedsLogin(
            "https://login.tailscale.com/a/abc".into(),
        ));
        Ok(())
    }
    fn serve(&self) -> Result<(), String> {
        self.serves.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn setup() -> (AppState, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let s = with_tailscale(
        AppState::for_tests(Arc::new(Store::memory().unwrap())),
        fake.clone(),
    );
    (s, fake)
}

/// A request from a phone on the home network.
fn at_home(mut req: Request<Body>) -> Request<Body> {
    let phone: std::net::SocketAddr = "192.168.1.30:50000".parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(phone));
    req
}

async fn page(s: &AppState) -> String {
    let res = router(s.clone())
        .oneshot(at_home(Request::get("/").body(Body::empty()).unwrap()))
        .await
        .unwrap();
    String::from_utf8_lossy(&res.into_body().collect().await.unwrap().to_bytes()).into_owned()
}

#[test]
fn reads_tailscale_status() {
    assert_eq!(parse_status(r#"{"BackendState":"NoState"}"#), TsStatus::Off);
    assert_eq!(
        parse_status(
            r#"{"BackendState":"NeedsLogin","AuthURL":"https://login.tailscale.com/a/1"}"#
        ),
        TsStatus::NeedsLogin("https://login.tailscale.com/a/1".into())
    );
    assert_eq!(
        parse_status(
            r#"{"BackendState":"Running","Self":{"DNSName":"loma-hub.tail1.ts.net."},"CertDomains":null}"#
        ),
        TsStatus::NoHttps {
            dns_name: "loma-hub.tail1.ts.net".into()
        }
    );
    assert_eq!(
        parse_status(
            r#"{"BackendState":"Running","Self":{"DNSName":"loma-hub.tail1.ts.net."},"CertDomains":["loma-hub.tail1.ts.net"]}"#
        ),
        TsStatus::Ready {
            url: "https://loma-hub.tail1.ts.net".into()
        }
    );
    assert_eq!(parse_status("not json"), TsStatus::Off);
}

#[tokio::test]
async fn the_page_walks_through_turning_it_on() {
    let (s, fake) = setup();
    assert!(page(&s).await.contains("Turn on remote access"));
    let res = router(s.clone())
        .oneshot(at_home(
            Request::post("/remote/on").body(Body::empty()).unwrap(),
        ))
        .await
        .unwrap();
    assert!(res.status().is_redirection() || res.status() == StatusCode::OK);
    assert_eq!(fake.ups.load(Ordering::SeqCst), 1);
    let p = page(&s).await;
    assert!(
        p.contains("Sign in to Tailscale") && p.contains("https://login.tailscale.com/a/abc"),
        "{p}"
    );

    *fake.status.lock().unwrap() = Some(TsStatus::NoHttps {
        dns_name: "loma-hub.tail1.ts.net".into(),
    });
    let p = page(&s).await;
    assert!(
        p.contains("Turn on HTTPS certificates")
            && p.contains("https://login.tailscale.com/admin/dns"),
        "{p}"
    );

    *fake.status.lock().unwrap() = Some(TsStatus::Ready {
        url: "https://loma-hub.tail1.ts.net".into(),
    });
    refresh(&*fake, &s);
    refresh(&*fake, &s);
    assert_eq!(
        fake.serves.load(Ordering::SeqCst),
        1,
        "serve is set up once"
    );
    let p = page(&s).await;
    assert!(p.contains("https://loma-hub.tail1.ts.net"), "{p}");
    // the QR pairing link now uses the https address
    assert!(p.contains("hub=https%3A%2F%2Floma-hub.tail1.ts.net"), "{p}");
    let res = router(s.clone())
        .oneshot(Request::get("/api/info").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let body =
        String::from_utf8_lossy(&res.into_body().collect().await.unwrap().to_bytes()).into_owned();
    assert!(
        body.contains(r#""remote":"https://loma-hub.tail1.ts.net""#),
        "{body}"
    );
}
