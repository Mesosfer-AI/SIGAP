use std::sync::OnceLock;

use axum::response::IntoResponse;
use http::{
    StatusCode,
    header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderValue},
};
use utoipa::OpenApi;

use crate::core::openapi::ApiDoc;

const DOCS_CACHE_CONTROL: &str = "public, max-age=300";
const SWAGGER_UI_CSP: &str = "default-src 'self'; script-src 'self' https://unpkg.com 'unsafe-inline'; style-src 'self' https://unpkg.com 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

const SWAGGER_UI_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>SIGAP-Rute BFF API - Swagger UI</title>
  <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5.18.2/swagger-ui.css" crossorigin="anonymous">
  <style>
    html { box-sizing: border-box; overflow-y: scroll; }
    *, *::before, *::after { box-sizing: inherit; }
    body { margin: 0; background: #fafafa; }
  </style>
</head>
<body>
  <div id="swagger-ui"></div>
  <script src="https://unpkg.com/swagger-ui-dist@5.18.2/swagger-ui-bundle.js" crossorigin="anonymous"></script>
  <script src="https://unpkg.com/swagger-ui-dist@5.18.2/swagger-ui-standalone-preset.js" crossorigin="anonymous"></script>
  <script>
    window.onload = function () {
      window.ui = SwaggerUIBundle({
        url: "/api-docs/openapi.json",
        dom_id: "#swagger-ui",
        deepLinking: true,
        displayRequestDuration: true,
        tryItOutEnabled: true,
        validatorUrl: null,
        presets: [
          SwaggerUIBundle.presets.apis,
          SwaggerUIStandalonePreset
        ],
        layout: "StandaloneLayout"
      });
    };
  </script>
</body>
</html>
"##;

static OPENAPI_JSON: OnceLock<String> = OnceLock::new();

fn cached_openapi_json() -> &'static str {
    OPENAPI_JSON.get_or_init(|| {
        ApiDoc::openapi()
            .to_pretty_json()
            .or_else(|_| ApiDoc::openapi().to_json())
            .unwrap_or_else(|_| "{}".to_owned())
    })
}

pub async fn openapi_json() -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static("application/json")),
            (CACHE_CONTROL, HeaderValue::from_static(DOCS_CACHE_CONTROL)),
        ],
        cached_openapi_json(),
    )
}

pub async fn swagger_ui() -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (
                CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            ),
            (CACHE_CONTROL, HeaderValue::from_static(DOCS_CACHE_CONTROL)),
            (
                CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(SWAGGER_UI_CSP),
            ),
        ],
        SWAGGER_UI_HTML,
    )
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use serde_json::Value;

    use super::*;

    #[tokio::test]
    async fn openapi_json_serves_cached_spec_with_expected_headers() {
        let response = openapi_json().await.into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get_all(CONTENT_TYPE).iter().count(), 1);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some(DOCS_CACHE_CONTROL)
        );

        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("openapi_json body should be readable");
        let spec: Value =
            serde_json::from_slice(&bytes).expect("openapi_json body should be valid JSON");

        assert!(
            spec["openapi"]
                .as_str()
                .is_some_and(|version| version.starts_with("3.1"))
        );
        assert_eq!(spec["info"]["title"], "SIGAP-Rute BFF API");
        assert!(spec["paths"]["/bff/v1/health"]["get"].is_object());
    }

    #[tokio::test]
    async fn swagger_ui_serves_html_with_csp_and_pinned_assets() {
        let response = swagger_ui().await.into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get_all(CONTENT_TYPE).iter().count(), 1);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some(DOCS_CACHE_CONTROL)
        );
        let csp = response
            .headers()
            .get(CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok())
            .expect("Content-Security-Policy header should be present");
        assert_eq!(csp, SWAGGER_UI_CSP);
        assert!(csp.contains("img-src 'self' data: blob:"));
        assert!(csp.contains("blob:"));
        assert!(csp.contains("object-src 'none'"));
        assert!(csp.contains("base-uri 'self'"));
        assert!(csp.contains("frame-ancestors 'none'"));

        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("swagger_ui body should be readable");
        let html = std::str::from_utf8(&bytes).expect("swagger_ui body should be UTF-8 HTML");

        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("https://unpkg.com/swagger-ui-dist@5.18.2/swagger-ui.css"));
        assert!(html.contains("https://unpkg.com/swagger-ui-dist@5.18.2/swagger-ui-bundle.js"));
        assert!(
            html.contains(
                "https://unpkg.com/swagger-ui-dist@5.18.2/swagger-ui-standalone-preset.js"
            )
        );
        assert!(html.contains("url: \"/api-docs/openapi.json\""));
        assert!(html.contains("deepLinking: true"));
        assert!(html.contains("displayRequestDuration: true"));
        assert!(html.contains("tryItOutEnabled: true"));
        assert!(html.contains("validatorUrl: null"));
        assert!(html.contains("layout: \"StandaloneLayout\""));
    }
}
