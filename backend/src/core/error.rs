use std::borrow::Cow;

use axum::{
    Json,
    response::{IntoResponse, Response},
};
use http::{
    StatusCode,
    header::{HeaderValue, RETRY_AFTER},
};
use serde::Serialize;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("bad request: {0}")]
    BadRequest(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("unauthorized: {0}")]
    Unauthorized(String),

    #[error("rate limited: {message}")]
    RateLimited {
        message: String,
        retry_after_secs: u64,
    },

    #[error("upstream error: {0}")]
    Upstream(String),

    #[error("service unavailable: {0}")]
    ServiceUnavailable(String),

    #[error("storage error: {0}")]
    Storage(String),

    #[error("internal error: {0}")]
    Internal(String),
}

#[derive(Debug, Serialize)]
struct ErrorBody<'a> {
    error: Cow<'a, str>,
    code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_after_secs: Option<u64>,
}

/// Standard JSON error response payload returned by the SIGAP-Rute API.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ErrorResponse {
    /// Client-safe error message (5xx variants omit raw internal details).
    #[schema(example = "bad request: coordinates are outside Indonesia bounding box")]
    pub error: String,
    /// Machine-readable error code (e.g. `BAD_REQUEST`, `RATE_LIMITED`, `UPSTREAM_ERROR`).
    #[schema(example = "BAD_REQUEST")]
    pub code: String,
    /// Seconds to wait before retrying; included only on `429 Too Many Requests` responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(example = 60)]
    pub retry_after_secs: Option<u64>,
}

impl AppError {
    pub fn status_code(&self) -> StatusCode {
        self.parts().0
    }

    pub fn error_code(&self) -> &'static str {
        self.parts().1
    }

    // Returns a client-safe message; 5xx variants omit raw internal details.
    pub fn public_message(&self) -> Cow<'_, str> {
        match self {
            Self::BadRequest(_)
            | Self::NotFound(_)
            | Self::Unauthorized(_)
            | Self::RateLimited { .. } => Cow::Owned(self.to_string()),
            Self::Upstream(_) => Cow::Borrowed("upstream service error"),
            Self::ServiceUnavailable(_) => Cow::Borrowed("service unavailable"),
            Self::Storage(_) => Cow::Borrowed("storage error"),
            Self::Internal(_) => Cow::Borrowed("internal server error"),
        }
    }

    fn parts(&self) -> (StatusCode, &'static str, Option<u64>) {
        match self {
            Self::BadRequest(_) => (StatusCode::BAD_REQUEST, "BAD_REQUEST", None),
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "NOT_FOUND", None),
            Self::Unauthorized(_) => (StatusCode::UNAUTHORIZED, "UNAUTHORIZED", None),
            Self::RateLimited {
                retry_after_secs, ..
            } => (
                StatusCode::TOO_MANY_REQUESTS,
                "RATE_LIMITED",
                Some(*retry_after_secs),
            ),
            Self::Upstream(_) => (StatusCode::BAD_GATEWAY, "UPSTREAM_ERROR", None),
            Self::ServiceUnavailable(_) => {
                (StatusCode::SERVICE_UNAVAILABLE, "SERVICE_UNAVAILABLE", None)
            }
            Self::Storage(_) => (StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", None),
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", None),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, retry_after_secs) = self.parts();
        let diagnostic = self.to_string();

        if status.is_server_error() {
            tracing::error!(status = status.as_u16(), code, error = %diagnostic, "request failed");
        } else if let Some(secs) = retry_after_secs {
            tracing::warn!(
                status = status.as_u16(),
                code,
                retry_after_secs = secs,
                error = %diagnostic,
                "request rate limited"
            );
        } else {
            tracing::warn!(status = status.as_u16(), code, error = %diagnostic, "request rejected");
        }

        let body = ErrorBody {
            error: self.public_message(),
            code,
            retry_after_secs,
        };

        let mut response = (status, Json(body)).into_response();

        if let Some(secs) = retry_after_secs {
            response
                .headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(secs));
        }

        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use http::{HeaderMap, header::CONTENT_TYPE};
    use serde_json::{Value, json};

    async fn decode_error_response(error: AppError) -> (StatusCode, HeaderMap, Value) {
        let response = error.into_response();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("response body should be readable");
        let payload: Value =
            serde_json::from_slice(&bytes).expect("response body should be valid json");
        (status, headers, payload)
    }

    #[tokio::test]
    async fn maps_client_error_variants_to_expected_status_and_json() {
        let cases = [
            (
                AppError::BadRequest("invalid region".to_owned()),
                StatusCode::BAD_REQUEST,
                "BAD_REQUEST",
                "bad request: invalid region",
            ),
            (
                AppError::NotFound("region not found".to_owned()),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                "not found: region not found",
            ),
            (
                AppError::Unauthorized("missing token".to_owned()),
                StatusCode::UNAUTHORIZED,
                "UNAUTHORIZED",
                "unauthorized: missing token",
            ),
        ];

        for (error, expected_status, expected_code, expected_message) in cases {
            assert_eq!(error.status_code(), expected_status);
            assert_eq!(error.error_code(), expected_code);
            assert_eq!(error.public_message().as_ref(), expected_message);
            assert_eq!(error.to_string(), expected_message);

            let (status, headers, payload) = decode_error_response(error).await;

            assert_eq!(status, expected_status);
            assert_eq!(
                headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
                Some("application/json")
            );
            assert!(headers.get(RETRY_AFTER).is_none());
            assert_eq!(
                payload,
                json!({
                    "error": expected_message,
                    "code": expected_code,
                })
            );
            assert!(payload.get("retry_after_secs").is_none());
        }
    }

    #[tokio::test]
    async fn sanitizes_server_error_responses_while_preserving_display_diagnostics() {
        let cases = [
            (
                AppError::Upstream("https://magma.esdm.go.id/api?token=abc timed out".to_owned()),
                StatusCode::BAD_GATEWAY,
                "UPSTREAM_ERROR",
                "upstream service error",
                "upstream error: https://magma.esdm.go.id/api?token=abc timed out",
                "token=abc",
            ),
            (
                AppError::Storage(
                    "sqlx: relation \"secret_table\" failed on 10.0.0.5:5432".to_owned(),
                ),
                StatusCode::INTERNAL_SERVER_ERROR,
                "STORAGE_ERROR",
                "storage error",
                "storage error: sqlx: relation \"secret_table\" failed on 10.0.0.5:5432",
                "secret_table",
            ),
            (
                AppError::Internal("redis key sigap:auth:token corrupted".to_owned()),
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                "internal server error",
                "internal error: redis key sigap:auth:token corrupted",
                "sigap:auth:token",
            ),
        ];

        for (
            error,
            expected_status,
            expected_code,
            expected_public_message,
            expected_diagnostic,
            leaked_fragment,
        ) in cases
        {
            assert_eq!(error.status_code(), expected_status);
            assert_eq!(error.error_code(), expected_code);
            assert_eq!(error.public_message().as_ref(), expected_public_message);
            assert_eq!(error.to_string(), expected_diagnostic);

            let (status, headers, payload) = decode_error_response(error).await;

            assert_eq!(status, expected_status);
            assert_eq!(
                headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
                Some("application/json")
            );
            assert!(headers.get(RETRY_AFTER).is_none());
            assert_eq!(
                payload,
                json!({
                    "error": expected_public_message,
                    "code": expected_code,
                })
            );
            assert!(payload.get("retry_after_secs").is_none());
            assert!(!payload.to_string().contains(leaked_fragment));
        }
    }

    #[tokio::test]
    async fn rate_limited_sets_retry_after_header_and_json_field() {
        let error = AppError::RateLimited {
            message: "quota exceeded".to_owned(),
            retry_after_secs: 45,
        };
        assert_eq!(error.status_code(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(error.error_code(), "RATE_LIMITED");

        let (status, headers, payload) = decode_error_response(error).await;

        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(
            headers.get(RETRY_AFTER).and_then(|v| v.to_str().ok()),
            Some("45")
        );
        assert_eq!(
            payload,
            json!({
                "error": "rate limited: quota exceeded",
                "code": "RATE_LIMITED",
                "retry_after_secs": 45,
            })
        );
    }

    #[tokio::test]
    async fn rate_limited_preserves_zero_retry_after_secs() {
        let error = AppError::RateLimited {
            message: "burst limit hit".to_owned(),
            retry_after_secs: 0,
        };

        let (status, headers, payload) = decode_error_response(error).await;

        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            headers.get(RETRY_AFTER).and_then(|v| v.to_str().ok()),
            Some("0")
        );
        assert_eq!(payload["retry_after_secs"], json!(0));
    }

    #[test]
    fn app_result_alias_supports_standard_result_operations() {
        fn parse_positive(value: i32) -> AppResult<u32> {
            u32::try_from(value).map_err(|_| AppError::BadRequest("bad input".to_owned()))
        }

        assert_eq!(parse_positive(200).ok(), Some(200));
        assert_eq!(
            parse_positive(-1).err().map(|err| err.error_code()),
            Some("BAD_REQUEST")
        );
    }

    #[test]
    fn error_response_serializes_identically_to_error_body() {
        let cases = [
            ("bad request: invalid region", "BAD_REQUEST", None),
            ("rate limited: quota exceeded", "RATE_LIMITED", Some(60)),
            ("rate limited: burst limit hit", "RATE_LIMITED", Some(0)),
        ];

        for (message, code, retry_after_secs) in cases {
            let body = ErrorBody {
                error: Cow::Borrowed(message),
                code,
                retry_after_secs,
            };
            let dto = ErrorResponse {
                error: message.to_owned(),
                code: code.to_owned(),
                retry_after_secs,
            };

            let body_json = serde_json::to_value(&body).expect("ErrorBody should serialize");
            let dto_json = serde_json::to_value(&dto).expect("ErrorResponse should serialize");

            assert_eq!(dto_json, body_json);

            let body_obj = body_json
                .as_object()
                .expect("ErrorBody should serialize as a JSON object");
            let dto_obj = dto_json
                .as_object()
                .expect("ErrorResponse should serialize as a JSON object");
            assert_eq!(dto_obj.len(), body_obj.len());
            for key in body_obj.keys() {
                assert!(dto_obj.contains_key(key), "missing key {key}");
            }

            match retry_after_secs {
                None => assert!(!dto_obj.contains_key("retry_after_secs")),
                Some(expected) => assert_eq!(dto_json["retry_after_secs"], json!(expected)),
            }
        }
    }
}
