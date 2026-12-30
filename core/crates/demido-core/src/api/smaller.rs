//! What Demido sends to another computer goes compressed (DECISIONS F51): the window's own files are a third of their size,
//! long lists a tenth. On this computer nothing is, where it would only cost time.

use axum::extract::Request;
use axum::http::{StatusCode, header};
use tower_http::compression::predicate::Predicate;
use tower_http::compression::{CompressionLayer, CompressionLevel};

/// Text of a known length, long enough to be worth it. An answer that comes in pieces has none and is left alone, so that
/// no piece waits for the next in the compressor; pictures, sound and packed files are small already.
#[derive(Clone, Copy)]
pub(super) struct Worth;

const AT_LEAST: u64 = 1024;

impl Predicate for Worth {
    fn should_compress<B>(&self, response: &axum::http::Response<B>) -> bool
    where
        B: axum::body::HttpBody,
    {
        let kind = response.headers().get(header::CONTENT_TYPE).and_then(|k| k.to_str().ok()).unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim();
        let text = matches!(kind, "text/html" | "text/css" | "text/javascript" | "text/plain" | "text/markdown" | "application/json" | "image/svg+xml");
        text && response.status() != StatusCode::PARTIAL_CONTENT && response.body().size_hint().exact().is_some_and(|n| n >= AT_LEAST)
    }
}

pub(super) fn layer() -> CompressionLayer<Worth> {
    CompressionLayer::new().quality(CompressionLevel::Default).compress_when(Worth)
}

/// A browser on this computer is sent things as they are: they do not travel.
pub(super) async fn as_it_is_here(mut request: Request) -> Request {
    if super::host_of(request.headers(), request.uri()).is_some_and(crate::signin::this_computer) {
        request.headers_mut().remove(header::ACCEPT_ENCODING);
    }
    request
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{HeaderMap, Version};
    use axum::response::IntoResponse;
    use axum::routing::get;
    use axum::{Router, middleware};
    use std::io::Read;
    use tower::ServiceExt;

    const LONG: &str = "The heron stood in the shallows and waited. ";

    fn served() -> Router {
        let long = || LONG.repeat(200);
        Router::new()
            .route("/list", get(move || async move { axum::Json(vec![long()]) }))
            .route("/short", get(|| async { axum::Json("small") }))
            .route("/picture", get(move || async move { ([(header::CONTENT_TYPE, "image/png")], long()) }))
            .route("/part", get(move || async move { (StatusCode::PARTIAL_CONTENT, [(header::CONTENT_TYPE, "text/plain"), (header::CONTENT_RANGE, "bytes 0-8799/9000")], long()) }))
            .route(
                "/in-pieces",
                get(|| async {
                    ([(header::CONTENT_TYPE, "application/json")], Body::from_stream(futures_util::stream::iter([Ok::<_, std::io::Error>(LONG.repeat(100)), Ok(LONG.repeat(100))]))).into_response()
                }),
            )
            .layer(layer())
            .layer(middleware::map_request(as_it_is_here))
    }

    async fn asked(path: &str, host: &str, accepts: &str) -> (HeaderMap, Vec<u8>) {
        let request = Request::builder().uri(path).version(Version::HTTP_11).header("host", host).header("accept-encoding", accepts).body(Body::empty()).unwrap();
        let response = served().oneshot(request).await.unwrap();
        let headers = response.headers().clone();
        (headers, axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec())
    }

    #[tokio::test]
    async fn long_text_goes_to_another_computer_compressed_and_whole() {
        let whole = serde_json::to_vec(&vec![LONG.repeat(200)]).unwrap();
        let (headers, sent) = asked("/list", "demido.my-net.ts.net", "gzip").await;
        assert_eq!((headers["content-encoding"].to_str().unwrap(), headers["vary"].to_str().unwrap()), ("gzip", "accept-encoding"));
        assert!(sent.len() * 10 < whole.len(), "{} of {}", sent.len(), whole.len());
        let mut back = Vec::new();
        flate2::read::GzDecoder::new(&sent[..]).read_to_end(&mut back).unwrap();
        assert_eq!(back, whole);
        // The better way where the browser can: over HTTPS they all do.
        assert_eq!(asked("/list", "192.168.1.20:7341", "gzip, deflate, br, zstd").await.0["content-encoding"], "br");
        // Not to one that cannot, and not on this computer.
        for (host, accepts) in [("demido.my-net.ts.net", "identity"), ("127.0.0.1:7341", "gzip, br"), ("localhost:7341", "gzip, br"), ("[::1]:7341", "gzip, br")] {
            let (headers, sent) = asked("/list", host, accepts).await;
            assert!(!headers.contains_key("content-encoding") && sent == whole, "{host} {accepts}");
        }
    }

    #[tokio::test]
    async fn what_is_small_packed_a_part_or_still_coming_is_sent_as_it_is() {
        for path in ["/short", "/picture", "/part", "/in-pieces"] {
            assert!(!asked(path, "demido.my-net.ts.net", "gzip, br").await.0.contains_key("content-encoding"), "{path}");
        }
    }
}
