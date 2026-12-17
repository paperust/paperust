//! The page of the remote API (`assets/remote.html`), gzipped at build time.

use paperust_net::http::{Body, Request, Response};
use paperust_web::matches_etag;

const PAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/remote.html.gz"));
const ETAG: &str = include_str!(concat!(env!("OUT_DIR"), "/remote.html.etag"));

/// The page, for `GET /`; 304 when the browser has it.
pub(crate) fn response(request: &Request) -> Response {
    let etag = format!("\"{ETAG}\"");
    let fresh = request.if_none_match.as_deref().is_some_and(|value| matches_etag(value, etag.as_bytes()));
    let headers = vec![("ETag", etag), ("Content-Encoding", "gzip".into())];
    if fresh {
        return Response { status: 304, content_type: "text/html", headers, body: Body::Length(PAGE.len()) };
    }
    Response { status: 200, content_type: "text/html", headers, body: Body::Bytes(PAGE.to_vec()) }
}
