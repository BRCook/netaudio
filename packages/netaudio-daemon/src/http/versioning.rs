use super::ApiError;
use axum::extract::Request;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

pub const MAJOR: u32 = 2;
pub const CONTRACT_VERSION: &str = "2.0.0";
const HEADER: &str = "netaudio-api-version";
const SUPPORTED: &str = "2";
/// Selects the version where a client can't send headers, such as a browser's
/// EventSource.
pub const PARAMETER: &str = "api_version";

/// Routes that answer without a version, so a client can find out which
/// version this server speaks.
pub fn open(path: &str) -> bool {
    matches!(
        path,
        "/api" | "/openapi.json" | "/server-info" | "/api/docs"
    ) || path.starts_with("/api/docs/")
}

pub fn descriptor() -> Value {
    json!({
        "major": MAJOR,
        "contract_version": CONTRACT_VERSION,
        "stability": "stable",
        "version_header": "NetAudio-API-Version",
        "version_parameter": PARAMETER,
        "openapi": "/openapi.json",
        "reference": "/api/docs",
    })
}

pub async fn select(request: Request, next: Next) -> Response {
    let mut headers = request.headers().get_all(HEADER).iter();
    let header = headers
        .next()
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
    let repeated = headers.next().is_some();
    let parameter = request.uri().query().and_then(|query| {
        url::form_urlencoded::parse(query.as_bytes())
            .find(|(name, _)| name == PARAMETER)
            .map(|(_, value)| value.into_owned())
    });
    let selected = header.or(parameter);
    let mut response = if repeated {
        ApiError::invalid("provide exactly one NetAudio-API-Version header").into_response()
    } else if let Some(version) = selected.as_deref()
        && version != SUPPORTED
    {
        ApiError {
            status: StatusCode::NOT_ACCEPTABLE,
            message: format!(
                "unsupported NetAudio-API-Version {version}; this server supports {SUPPORTED}"
            ),
        }
        .into_response()
    } else if selected.is_none()
        && request.method() != Method::OPTIONS
        && !open(request.uri().path())
    {
        ApiError::invalid(format!(
            "send NetAudio-API-Version: {SUPPORTED} with every request"
        ))
        .into_response()
    } else {
        next.run(request).await
    };
    response
        .headers_mut()
        .insert(HEADER, HeaderValue::from_static(SUPPORTED));
    response.headers_mut().append(
        header::VARY,
        HeaderValue::from_static("NetAudio-API-Version"),
    );
    response.headers_mut().append(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("NetAudio-API-Version"),
    );
    response
}
