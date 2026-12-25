use crate::schema::{ServiceResultExt, internal};
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{StreamExt, TryStreamExt, stream};
use raw::service::{OpenRawFileError, RawFile, RawService};
use serde::Deserialize;
use std::str::from_utf8;

const BINARY: HeaderValue = HeaderValue::from_static("application/octet-stream");
const PDF: HeaderValue = HeaderValue::from_static("application/pdf");
const TEXT: HeaderValue = HeaderValue::from_static("text/plain");
const UTF8_TEXT: HeaderValue = HeaderValue::from_static("text/plain; charset=utf-8");

#[derive(Deserialize)]
struct RawParams {
    #[serde(default)]
    key: String,
}

/// Serves decrypted files at `/raw/<folder id>/<path>?key=<folder key>`
pub fn router<RS>(raw_service: RS) -> Router
where
    RS: RawService + Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/raw/{folder}/{*path}", get(raw_file::<RS>))
        .with_state(raw_service)
}

async fn raw_file<RS>(
    State(raw_service): State<RS>,
    Path((folder, path)): Path<(String, String)>,
    Query(params): Query<RawParams>,
) -> Response
where
    RS: RawService + Clone + Send + Sync + 'static,
{
    let mut response = open(&raw_service, &folder, &path, &params.key)
        .await
        .unwrap_or_else(IntoResponse::into_response);

    let headers = response.headers_mut();
    // The decrypted content must not stay in the caches of proxies and browsers
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // The address holds the key
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        HeaderName::from_static("x-robots-tag"),
        HeaderValue::from_static("noindex"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // Uploaded files, such as SVG, must not run scripts on our domain. Browsers
    // refuse to show a sandboxed PDF, but its scripts have no access to the domain
    if headers.get(header::CONTENT_TYPE) != Some(&PDF) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox"),
        );
    }

    response
}

async fn open(
    raw_service: &impl RawService,
    folder: &str,
    path: &str,
    key: &str,
) -> Result<Response, (StatusCode, String)> {
    let key = key
        .parse()
        .map_err(|e: raw::crypto::InvalidKey| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let folder = folder.parse().map_err(|_| {
        let error = OpenRawFileError::FolderNotFound;
        (StatusCode::NOT_FOUND, error.to_string())
    })?;

    let RawFile {
        declared_type,
        size,
        content,
    } = raw_service
        .open_raw_file(folder, path, key)
        .await
        .split_business()
        .map_err(internal_error)?
        .map_err(|e| {
            let status = match e {
                OpenRawFileError::FolderNotFound | OpenRawFileError::FileNotFound => {
                    StatusCode::NOT_FOUND
                }
                OpenRawFileError::WrongKey => StatusCode::FORBIDDEN,
            };
            (status, e.to_string())
        })?;

    let mut content = Box::pin(content.map_err(internal));
    let start = content
        .try_next()
        .await
        .map_err(internal_error)?
        .unwrap_or_default();

    let headers = [
        (header::CONTENT_TYPE, content_type(&declared_type, &start)),
        (header::CONTENT_LENGTH, size.into()),
    ];
    let body = Body::from_stream(stream::iter([Ok(start)]).chain(content));

    Ok((headers, body).into_response())
}

fn internal_error(status: tonic::Status) -> (StatusCode, String) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        status.message().to_string(),
    )
}

/// Media keeps the type reported by the uploader. All text, including HTML and
/// scripts, becomes plain text, and everything else can only be downloaded
fn content_type(declared: &str, start: &[u8]) -> HeaderValue {
    let is_media = ["image/", "video/", "audio/"]
        .iter()
        .any(|prefix| declared.starts_with(prefix))
        // Systems take TypeScript files for MPEG-TS, which browsers do not play
        && declared != "video/mp2t";

    if is_media && let Ok(value) = declared.parse() {
        return value;
    }
    if PDF == declared {
        return PDF;
    }
    if is_utf8_text(start) {
        return UTF8_TEXT;
    }
    if declared.starts_with("text/") {
        return TEXT;
    }

    BINARY
}

/// The start may be cut in the middle of a character
fn is_utf8_text(start: &[u8]) -> bool {
    !start.contains(&0)
        && from_utf8(start)
            .err()
            .is_none_or(|e| e.error_len().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_keeps_its_type() {
        for declared in ["image/png", "image/svg+xml", "video/mp4", "audio/mpeg"] {
            assert_eq!(content_type(declared, b"\0"), declared);
        }
        assert_eq!(content_type("application/pdf", b"%PDF"), PDF);
    }

    #[test]
    fn text_is_never_rendered_or_executed() {
        for declared in ["text/html", "application/javascript", "video/mp2t", ""] {
            assert_eq!(content_type(declared, "<b>я".as_bytes()), UTF8_TEXT);
        }
        assert_eq!(content_type("text/html", b"\xff\xfe<\0"), TEXT);
    }

    #[test]
    fn text_may_be_cut_in_the_middle_of_a_character() {
        assert_eq!(content_type("", &"я".as_bytes()[..1]), UTF8_TEXT);
        assert_eq!(content_type("", b"\xffabc"), BINARY);
    }

    #[test]
    fn unknown_data_is_binary() {
        assert_eq!(content_type("application/zip", b"PK\0"), BINARY);
        assert_eq!(content_type("image/\n", b"\0"), BINARY);
    }
}
