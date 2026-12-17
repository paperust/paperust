//! The page of the remote API.

use paperust_net::http::{Request, Response};

/// The page, for `GET /`.
pub(crate) fn response(_: &Request) -> Response {
    Response::new(
        200,
        "text/html",
        "<!DOCTYPE html><title>Paperust remote</title><p>Paperust remote: the API is under /api/.".as_bytes().to_vec(),
    )
}
