//! Who may open the Hub page: devices on the home network, never through
//! Tailscale. Tailscale hands connections to the Hub from this computer's own
//! loopback address, so with remote access possible that address is refused.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use loma_hub::api::{AppState, router, serve};
use loma_hub::store::Store;
use loma_hub::tailscale::{Tailscale, TsStatus, with_tailscale};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

struct Joined;

impl Tailscale for Joined {
    fn status(&self) -> Result<TsStatus, String> {
        Ok(TsStatus::Off)
    }
    fn up(&self) -> Result<(), String> {
        Ok(())
    }
    fn serve(&self) -> Result<(), String> {
        Ok(())
    }
}

/// A Hub without the Tailscale program.
fn plain() -> AppState {
    let s = AppState::for_tests(Arc::new(Store::memory().unwrap()));
    s.store.set_setting("mqtt-password", "SECRETPW").unwrap();
    s
}

fn with_remote() -> AppState {
    with_tailscale(plain(), Arc::new(Joined))
}

async fn ask(s: &AppState, method: &str, path: &str, from: Option<&str>) -> (StatusCode, String) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "loma-hub:7811")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("on=1"))
        .unwrap();
    if let Some(from) = from {
        let from: SocketAddr = from.parse().unwrap();
        req.extensions_mut().insert(ConnectInfo(from));
    }
    let res = router(s.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn tailscale_cannot_open_the_page_or_press_its_buttons() {
    let s = with_remote();
    let code = s.store.new_code(s.now()).unwrap();
    for from in ["127.0.0.1:50000", "[::1]:50000", "[::ffff:127.0.0.1]:50000"] {
        let (status, body) = ask(&s, "GET", "/", Some(from)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{from}");
        assert!(!body.contains("SECRETPW"), "{from}");
        assert!(!body.contains(&code), "{from}");
        // it says where the page does open
        assert!(body.contains("http://192.168.1.20:7811"), "{body}");
        for button in ["/code", "/demo", "/keys/1/remove", "/remote/on"] {
            let (status, _) = ask(&s, "POST", button, Some(from)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{button} from {from}");
        }
    }
    assert_eq!(s.store.open_code(s.now()).unwrap(), Some(code));
}

#[tokio::test]
async fn an_unknown_sender_is_refused_when_remote_access_is_possible() {
    let (status, body) = ask(&with_remote(), "GET", "/", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!body.contains("SECRETPW"));
}

/// The computer's own Tailscale (not the Hub's) shows a visitor's Tailscale address.
#[tokio::test]
async fn tailscale_addresses_are_refused_on_any_hub() {
    for s in [plain(), with_remote()] {
        for from in [
            "100.64.0.9:50000",
            "100.127.255.254:50000",
            "[::ffff:100.64.0.9]:50000",
            "[fd7a:115c:a1e0::9]:50000",
        ] {
            let (status, _) = ask(&s, "GET", "/", Some(from)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{from}");
        }
    }
}

#[tokio::test]
async fn the_home_network_still_opens_the_page() {
    // the last is this computer opening its own home-network address
    for from in [
        "192.168.1.30:50000",
        "10.0.0.4:50000",
        "172.17.0.1:50000",
        "100.63.0.1:50000",
        "100.128.0.1:50000",
        "192.168.1.20:50000",
    ] {
        let (status, body) = ask(&with_remote(), "GET", "/", Some(from)).await;
        assert_eq!(status, StatusCode::OK, "{from}");
        assert!(body.contains("SECRETPW"), "{from}");
    }
}

#[tokio::test]
async fn without_tailscale_this_computer_opens_the_page() {
    let (status, _) = ask(&plain(), "GET", "/", Some("127.0.0.1:50000")).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn loma_still_works_through_tailscale() {
    let s = with_remote();
    let (status, _) = ask(&s, "GET", "/api/info", Some("127.0.0.1:50000")).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = ask(&s, "GET", "/api/info", Some("100.64.0.9:50000")).await;
    assert_eq!(status, StatusCode::OK);
}

/// Over a real connection, so the Hub program really passes the sender on.
#[tokio::test]
async fn a_real_connection_from_this_computer_is_refused() {
    async fn fetch(s: AppState) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hub = tokio::spawn(serve(listener, s));
        let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
        c.write_all(b"GET / HTTP/1.1\r\nhost: loma-hub:7811\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut got = String::new();
        c.read_to_string(&mut got).await.unwrap();
        hub.abort();
        got
    }
    let got = fetch(with_remote()).await;
    assert!(got.starts_with("HTTP/1.1 403"), "{got}");
    assert!(!got.contains("SECRETPW"));
    let got = fetch(plain()).await;
    assert!(got.starts_with("HTTP/1.1 200"), "{got}");
}
