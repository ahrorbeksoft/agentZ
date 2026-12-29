//! The OAuth port's fake-client tests: Zed's `oauth.rs` discovery, exchange, DCR and
//! callback-parsing cases, against `FakeHttpClient` (still no real traffic; the answers
//! are canned).

use std::sync::Arc;

use futures;
use http_client::{AsyncBody, HttpClient, Response};
use url::Url;

use super::discovery::*;
use super::flow::OAuthCallback;
use super::registration::{CIMD_URL, ResolvedClient, perform_dcr, resolve_client_registration};
use super::tokens::{OAuthTokenError, exchange_code, refresh_tokens};

// -- Test helpers for async/HTTP tests -----------------------------------

fn make_fake_http_client(
    handler: impl Fn(
        http_client::Request<AsyncBody>,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<Response<AsyncBody>>> + Send>,
    > + Send
    + Sync
    + 'static,
) -> Arc<dyn HttpClient> {
    http_client::FakeHttpClient::create(handler)
}

fn json_response(status: u16, body: &str) -> anyhow::Result<Response<AsyncBody>> {
    Ok(Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(AsyncBody::from(body.as_bytes().to_vec()))
        .expect("the response to build"))
}

// -- Discovery integration tests -----------------------------------------

#[test]
fn test_fetch_protected_resource_metadata() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains(".well-known/oauth-protected-resource") {
                    json_response(
                        200,
                        r#"{
                                "resource": "https://mcp.example.com",
                                "authorization_servers": ["https://auth.example.com"],
                                "scopes_supported": ["read", "write"]
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let server_url = Url::parse("https://mcp.example.com").expect("the URL to parse");
        let www_auth = WwwAuthenticate {
            resource_metadata: None,
            scope: None,
        };

        let metadata = fetch_protected_resource_metadata(&client, &server_url, &www_auth)
            .await
            .expect("the resource metadata");

        assert_eq!(metadata.resource.as_str(), "https://mcp.example.com/");
        assert_eq!(metadata.authorization_servers.len(), 1);
        assert_eq!(
            metadata.authorization_servers[0].as_str(),
            "https://auth.example.com/"
        );
        assert_eq!(
            metadata.scopes_supported,
            Some(vec!["read".to_string(), "write".to_string()])
        );
    });
}

#[test]
fn test_fetch_protected_resource_metadata_prefers_www_authenticate_url() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri == "https://mcp.example.com/custom-resource-metadata" {
                    json_response(
                        200,
                        r#"{
                                "resource": "https://mcp.example.com",
                                "authorization_servers": ["https://auth.example.com"]
                            }"#,
                    )
                } else {
                    json_response(500, r#"{"error": "should not be called"}"#)
                }
            })
        });

        let server_url = Url::parse("https://mcp.example.com").expect("the URL to parse");
        let www_auth = WwwAuthenticate {
            resource_metadata: Some(
                Url::parse("https://mcp.example.com/custom-resource-metadata")
                    .expect("the URL to parse"),
            ),
            scope: None,
        };

        let metadata = fetch_protected_resource_metadata(&client, &server_url, &www_auth)
            .await
            .expect("the resource metadata");

        assert_eq!(metadata.authorization_servers.len(), 1);
    });
}

#[test]
fn test_fetch_protected_resource_metadata_falls_back_when_header_url_fails() {
    // Reproduces the Pydantic Logfire case: the server's WWW-Authenticate
    // header contains a resource_metadata URL with a doubled path (e.g.
    // /mcp/mcp), which returns HTML instead of JSON. The client should
    // fall back to the RFC 9728 well-known URL, which works correctly.
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri == "https://mcp.example.com/.well-known/oauth-protected-resource/api/mcp/mcp"
                {
                    // Buggy header URL returns HTML (like a SPA catch-all).
                    Ok(Response::builder()
                        .status(200)
                        .header("Content-Type", "text/html")
                        .body(AsyncBody::from(b"<!doctype html><html></html>".to_vec()))
                        .expect("the response to build"))
                } else if uri
                    == "https://mcp.example.com/.well-known/oauth-protected-resource/api/mcp"
                {
                    // Correct well-known URL returns valid metadata.
                    json_response(
                        200,
                        r#"{
                                "resource": "https://mcp.example.com/api/mcp",
                                "authorization_servers": ["https://auth.example.com"]
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let server_url = Url::parse("https://mcp.example.com/api/mcp").expect("the URL to parse");
        let www_auth = WwwAuthenticate {
            resource_metadata: Some(
                // Buggy URL with doubled path component.
                Url::parse(
                    "https://mcp.example.com/.well-known/oauth-protected-resource/api/mcp/mcp",
                )
                .expect("the URL to parse"),
            ),
            scope: None,
        };

        let metadata = fetch_protected_resource_metadata(&client, &server_url, &www_auth)
            .await
            .expect("the resource metadata");

        assert_eq!(
            metadata.resource.as_str(),
            "https://mcp.example.com/api/mcp"
        );
        assert_eq!(
            metadata.authorization_servers[0].as_str(),
            "https://auth.example.com/"
        );
    });
}

#[test]
fn test_fetch_protected_resource_metadata_rejects_cross_origin_url() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                // The cross-origin URL should NOT be fetched; only the
                // well-known fallback at the server's own origin should be.
                if uri.contains("attacker.example.com") {
                    panic!("should not fetch cross-origin resource_metadata URL");
                } else if uri.contains(".well-known/oauth-protected-resource") {
                    json_response(
                        200,
                        r#"{
                                "resource": "https://mcp.example.com",
                                "authorization_servers": ["https://auth.example.com"]
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let server_url = Url::parse("https://mcp.example.com").expect("the URL to parse");
        let www_auth = WwwAuthenticate {
            resource_metadata: Some(
                Url::parse("https://attacker.example.com/fake-metadata").expect("the URL to parse"),
            ),
            scope: None,
        };

        let metadata = fetch_protected_resource_metadata(&client, &server_url, &www_auth)
            .await
            .expect("the resource metadata");

        // Should have used the fallback well-known URL, not the attacker's.
        assert_eq!(metadata.resource.as_str(), "https://mcp.example.com/");
    });
}

#[test]
fn test_fetch_auth_server_metadata() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains(".well-known/oauth-authorization-server") {
                    json_response(
                        200,
                        r#"{
                                "issuer": "https://auth.example.com",
                                "authorization_endpoint": "https://auth.example.com/authorize",
                                "token_endpoint": "https://auth.example.com/token",
                                "registration_endpoint": "https://auth.example.com/register",
                                "code_challenge_methods_supported": ["S256"],
                                "client_id_metadata_document_supported": true
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let issuer = Url::parse("https://auth.example.com").expect("the URL to parse");
        let metadata = fetch_auth_server_metadata(&client, &issuer)
            .await
            .expect("the auth server metadata");

        assert_eq!(metadata.issuer.as_str(), "https://auth.example.com/");
        assert_eq!(
            metadata.authorization_endpoint.as_str(),
            "https://auth.example.com/authorize"
        );
        assert_eq!(
            metadata.token_endpoint.as_str(),
            "https://auth.example.com/token"
        );
        assert!(metadata.registration_endpoint.is_some());
        assert!(metadata.client_id_metadata_document_supported);
        assert_eq!(
            metadata.code_challenge_methods_supported,
            Some(vec!["S256".to_string()])
        );
    });
}

#[test]
fn test_fetch_auth_server_metadata_falls_back_to_oidc() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains("openid-configuration") {
                    json_response(
                        200,
                        r#"{
                                "issuer": "https://auth.example.com",
                                "authorization_endpoint": "https://auth.example.com/authorize",
                                "token_endpoint": "https://auth.example.com/token",
                                "code_challenge_methods_supported": ["S256"]
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let issuer = Url::parse("https://auth.example.com").expect("the URL to parse");
        let metadata = fetch_auth_server_metadata(&client, &issuer)
            .await
            .expect("the auth server metadata");

        assert_eq!(
            metadata.authorization_endpoint.as_str(),
            "https://auth.example.com/authorize"
        );
        assert!(!metadata.client_id_metadata_document_supported);
    });
}

#[test]
fn test_fetch_auth_server_metadata_rejects_issuer_mismatch() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains(".well-known/oauth-authorization-server") {
                    // Response claims to be a different issuer.
                    json_response(
                        200,
                        r#"{
                                "issuer": "https://evil.example.com",
                                "authorization_endpoint": "https://evil.example.com/authorize",
                                "token_endpoint": "https://evil.example.com/token",
                                "code_challenge_methods_supported": ["S256"]
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let issuer = Url::parse("https://auth.example.com").expect("the URL to parse");
        let result = fetch_auth_server_metadata(&client, &issuer).await;

        assert!(result.is_err());
        let err_msg = result.expect_err("an error").to_string();
        assert!(
            err_msg.contains("issuer mismatch"),
            "unexpected error: {}",
            err_msg
        );
    });
}

#[test]
fn test_fetch_auth_server_metadata_missing_issuer() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains(".well-known/oauth-authorization-server") {
                    json_response(
                        200,
                        r#"{
                                "authorization_endpoint": "https://auth.example.com/authorize",
                                "token_endpoint": "https://auth.example.com/token",
                                "code_challenge_methods_supported": ["S256"]
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let issuer = Url::parse("https://auth.example.com").expect("the URL to parse");
        let result = fetch_auth_server_metadata(&client, &issuer).await;
        let err_msg = result.expect_err("an error").to_string();
        assert!(
            err_msg.contains("missing issuer"),
            "unexpected error: {err_msg}"
        );
    });
}

/// A document that can't be had says why, without a word of what the server sent.
#[test]
fn test_metadata_errors_say_why_and_never_reflect_the_response() {
    futures::executor::block_on(async {
        let issuer = Url::parse("https://auth.example.com").expect("the URL to parse");
        for (status, body, cause) in [
            (503, "{}", "answered 503"),
            (200, r#"{"issuer": ["shh"]}"#, "isn't valid JSON"),
            (200, r#"{"issuer": "shh"}"#, "isn't valid JSON"),
        ] {
            let client = make_fake_http_client(move |_req| {
                Box::pin(async move { json_response(status, body) })
            });
            let error = fetch_auth_server_metadata(&client, &issuer)
                .await
                .expect_err("an error");
            let rendered = format!("{error:#}");
            assert!(rendered.contains(cause), "unexpected error: {rendered}");
            assert!(!rendered.contains("shh"), "the response leaked: {rendered}");
        }

        let client = make_fake_http_client(|_req| {
            Box::pin(
                async move { json_response(201, r#"{"client_id": 1, "client_secret": "shh"}"#) },
            )
        });
        let endpoint = Url::parse("https://auth.example.com/register").expect("the URL to parse");
        let error = perform_dcr(&client, &endpoint, "http://127.0.0.1:1/callback", None, &[])
            .await
            .expect_err("an error");
        let rendered = format!("{error:#}");
        assert!(
            rendered.contains("isn't valid JSON"),
            "unexpected error: {rendered}"
        );
        assert!(!rendered.contains("shh"), "the response leaked: {rendered}");
    });
}

#[test]
fn test_fetch_auth_server_metadata_unsafe_authorization_endpoint() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains(".well-known/oauth-authorization-server") {
                    // The metadata's authorize page points at a link-local address.
                    json_response(
                        200,
                        r#"{
                                "issuer": "https://auth.example.com",
                                "authorization_endpoint": "https://169.254.169.254/authorize",
                                "token_endpoint": "https://auth.example.com/token",
                                "code_challenge_methods_supported": ["S256"]
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let issuer = Url::parse("https://auth.example.com").expect("the URL to parse");
        let result = fetch_auth_server_metadata(&client, &issuer).await;
        let err = result.expect_err("an error");
        let rendered = format!("{err} {err:#}");
        assert!(
            !rendered.contains("169.254.169.254"),
            "the endpoint leaked into the error: {rendered}"
        );
    });
}

// -- Full discover integration tests -------------------------------------

#[test]
fn test_full_discover_with_cimd() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains("oauth-protected-resource") {
                    json_response(
                        200,
                        r#"{
                                "resource": "https://mcp.example.com",
                                "authorization_servers": ["https://auth.example.com"],
                                "scopes_supported": ["mcp:read"]
                            }"#,
                    )
                } else if uri.contains("oauth-authorization-server") {
                    json_response(
                        200,
                        r#"{
                                "issuer": "https://auth.example.com",
                                "authorization_endpoint": "https://auth.example.com/authorize",
                                "token_endpoint": "https://auth.example.com/token",
                                "code_challenge_methods_supported": ["S256"],
                                "client_id_metadata_document_supported": true
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let server_url = Url::parse("https://mcp.example.com").expect("the URL to parse");
        let www_auth = WwwAuthenticate {
            resource_metadata: None,
            scope: None,
        };

        let discovery = discover(&client, &server_url, &www_auth)
            .await
            .expect("discovery to succeed");
        let ResolvedClient::Registration(registration) = resolve_client_registration(
            &client,
            &discovery,
            "http://127.0.0.1:12345/callback",
            None,
            None,
        )
        .await
        .expect("a client registration") else {
            panic!("a client registration");
        };

        assert_eq!(registration.client_id, CIMD_URL);
        assert_eq!(registration.client_secret, None);
        assert_eq!(discovery.scopes, vec!["mcp:read"]);
    });
}

#[test]
fn test_full_discover_with_dcr_fallback() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains("oauth-protected-resource") {
                    json_response(
                        200,
                        r#"{
                                "resource": "https://mcp.example.com",
                                "authorization_servers": ["https://auth.example.com"]
                            }"#,
                    )
                } else if uri.contains("oauth-authorization-server") {
                    json_response(
                        200,
                        r#"{
                                "issuer": "https://auth.example.com",
                                "authorization_endpoint": "https://auth.example.com/authorize",
                                "token_endpoint": "https://auth.example.com/token",
                                "registration_endpoint": "https://auth.example.com/register",
                                "code_challenge_methods_supported": ["S256"],
                                "client_id_metadata_document_supported": false
                            }"#,
                    )
                } else if uri.contains("/register") {
                    json_response(
                        201,
                        r#"{
                                "client_id": "dcr-minted-id-123",
                                "client_secret": "dcr-secret-456"
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let server_url = Url::parse("https://mcp.example.com").expect("the URL to parse");
        let www_auth = WwwAuthenticate {
            resource_metadata: None,
            scope: Some(vec!["files:read".into()]),
        };

        let discovery = discover(&client, &server_url, &www_auth)
            .await
            .expect("discovery to succeed");
        let ResolvedClient::Registration(registration) = resolve_client_registration(
            &client,
            &discovery,
            "http://127.0.0.1:9999/callback",
            None,
            None,
        )
        .await
        .expect("a client registration") else {
            panic!("a client registration");
        };

        assert_eq!(registration.client_id, "dcr-minted-id-123");
        assert_eq!(
            registration.client_secret.as_deref(),
            Some("dcr-secret-456")
        );
        assert_eq!(discovery.scopes, vec!["files:read"]);
    });
}

#[test]
fn test_discover_fails_without_pkce_support() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains("oauth-protected-resource") {
                    json_response(
                        200,
                        r#"{
                                "resource": "https://mcp.example.com",
                                "authorization_servers": ["https://auth.example.com"]
                            }"#,
                    )
                } else if uri.contains("oauth-authorization-server") {
                    json_response(
                        200,
                        r#"{
                                "issuer": "https://auth.example.com",
                                "authorization_endpoint": "https://auth.example.com/authorize",
                                "token_endpoint": "https://auth.example.com/token"
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let server_url = Url::parse("https://mcp.example.com").expect("the URL to parse");
        let www_auth = WwwAuthenticate {
            resource_metadata: None,
            scope: None,
        };

        let result = discover(&client, &server_url, &www_auth).await;
        assert!(result.is_err());
        let err_msg = result.expect_err("an error").to_string();
        assert!(
            err_msg.contains("code_challenge_methods_supported"),
            "unexpected error: {}",
            err_msg
        );
    });
}

// -- Token exchange integration tests ------------------------------------

#[test]
fn test_exchange_code_success() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains("/token") {
                    json_response(
                        200,
                        r#"{
                                "access_token": "new_access_token",
                                "refresh_token": "new_refresh_token",
                                "expires_in": 3600,
                                "token_type": "Bearer"
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let metadata = AuthServerMetadata {
            issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
            authorization_endpoint: Url::parse("https://auth.example.com/authorize")
                .expect("the URL to parse"),
            token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
            revocation_endpoint: None,
            registration_endpoint: None,
            code_challenge_methods_supported: Some(vec!["S256".into()]),
            client_id_metadata_document_supported: true,
            grant_types_supported: None,
        };

        let tokens = exchange_code(
            &client,
            &metadata,
            "auth_code_123",
            CIMD_URL,
            "http://127.0.0.1:9999/callback",
            "verifier_abc",
            "https://mcp.example.com",
            None,
        )
        .await
        .expect("the exchange to succeed");

        assert_eq!(tokens.access_token, "new_access_token");
        assert_eq!(tokens.refresh_token.as_deref(), Some("new_refresh_token"));
        assert!(tokens.expires_at.is_some());
    });
}

#[test]
fn test_refresh_tokens_success() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|req| {
            Box::pin(async move {
                let uri = req.uri().to_string();
                if uri.contains("/token") {
                    json_response(
                        200,
                        r#"{
                                "access_token": "refreshed_token",
                                "expires_in": 1800,
                                "token_type": "Bearer"
                            }"#,
                    )
                } else {
                    json_response(404, "{}")
                }
            })
        });

        let token_endpoint =
            Url::parse("https://auth.example.com/token").expect("the URL to parse");

        let tokens = refresh_tokens(
            &client,
            &token_endpoint,
            "old_refresh_token",
            CIMD_URL,
            "https://mcp.example.com",
            None,
        )
        .await
        .expect("the refresh to succeed");

        assert_eq!(tokens.access_token, "refreshed_token");
        assert_eq!(tokens.refresh_token, None);
        assert!(tokens.expires_at.is_some());
    });
}

#[test]
fn test_exchange_code_failure() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|_req| {
            Box::pin(async move { json_response(400, r#"{"error": "invalid_grant"}"#) })
        });

        let metadata = AuthServerMetadata {
            issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
            authorization_endpoint: Url::parse("https://auth.example.com/authorize")
                .expect("the URL to parse"),
            token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
            revocation_endpoint: None,
            registration_endpoint: None,
            code_challenge_methods_supported: Some(vec!["S256".into()]),
            client_id_metadata_document_supported: true,
            grant_types_supported: None,
        };

        let result = exchange_code(
            &client,
            &metadata,
            "bad_code",
            "client",
            "http://127.0.0.1:1/callback",
            "verifier",
            "https://mcp.example.com",
            None,
        )
        .await;

        let err = result.expect_err("an error");
        let token_error = err
            .downcast_ref::<OAuthTokenError>()
            .expect("expected OAuthTokenError");
        assert_eq!(
            *token_error,
            OAuthTokenError {
                error: "invalid_grant".into(),
            }
        );
        assert!(token_error.is_invalid_grant());
    });
}

#[test]
fn test_token_error_never_reflects_the_response() {
    futures::executor::block_on(async {
        let metadata = AuthServerMetadata {
            issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
            authorization_endpoint: Url::parse("https://auth.example.com/authorize")
                .expect("the URL to parse"),
            token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
            revocation_endpoint: None,
            registration_endpoint: None,
            code_challenge_methods_supported: Some(vec!["S256".into()]),
            client_id_metadata_document_supported: true,
            grant_types_supported: None,
        };

        // `error_description` is reflected text, never shown. `invalid_grant` (a safe fixed
        // code) still comes through.
        let client = make_fake_http_client(|_req| {
            Box::pin(async move {
                json_response(
                    400,
                    r#"{"error": "invalid_grant",
                        "error_description": "http://leaky.example/path?code=shh"}"#,
                )
            })
        });
        let err = exchange_code(
            &client,
            &metadata,
            "code",
            "client",
            "http://127.0.0.1:1/callback",
            "v",
            "https://mcp.example.com",
            None,
        )
        .await
        .expect_err("an error");
        let rendered = format!("{err} {err:#} {err:?}");
        assert!(rendered.contains("invalid_grant"), "unexpected: {rendered}");
        assert!(
            !rendered.contains("leaky.example") && !rendered.contains("shh"),
            "the response leaked: {rendered}"
        );

        // Even a reflected `error` field shows only a fixed word.
        let client = make_fake_http_client(|_req| {
            Box::pin(
                async move { json_response(400, r#"{"error": "http://leaky.example/token"}"#) },
            )
        });
        let err = exchange_code(
            &client,
            &metadata,
            "code",
            "client",
            "http://127.0.0.1:1/callback",
            "v",
            "https://mcp.example.com",
            None,
        )
        .await
        .expect_err("an error");
        let rendered = format!("{err} {err:#} {err:?}");
        assert!(rendered.contains("unknown"), "unexpected: {rendered}");
        assert!(
            !rendered.contains("leaky.example"),
            "the error code leaked: {rendered}"
        );
    });
}

// -- DCR integration tests -----------------------------------------------

#[test]
fn test_perform_dcr() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|_req| {
            Box::pin(async move {
                json_response(
                    201,
                    r#"{
                            "client_id": "dynamic-client-001",
                            "client_secret": "dynamic-secret-001"
                        }"#,
                )
            })
        });

        let endpoint = Url::parse("https://auth.example.com/register").expect("the URL to parse");
        let registration = perform_dcr(
            &client,
            &endpoint,
            "http://127.0.0.1:9999/callback",
            None,
            &[],
        )
        .await
        .expect("the registration");

        assert_eq!(registration.client_id, "dynamic-client-001");
        assert_eq!(
            registration.client_secret.as_deref(),
            Some("dynamic-secret-001")
        );
    });
}

#[test]
fn test_perform_dcr_failure() {
    futures::executor::block_on(async {
        let client = make_fake_http_client(|_req| {
            Box::pin(async move { json_response(403, r#"{"error": "registration_not_allowed"}"#) })
        });

        let endpoint = Url::parse("https://auth.example.com/register").expect("the URL to parse");
        let result = perform_dcr(
            &client,
            &endpoint,
            "http://127.0.0.1:9999/callback",
            None,
            &[],
        )
        .await;

        assert!(result.is_err());
        assert!(result.expect_err("an error").to_string().contains("403"));
    });
}

// -- OAuthCallback parse tests -------------------------------------------

#[test]
fn test_oauth_callback_parse_query_with_extra_params() {
    let callback = OAuthCallback::parse_query("code=test_auth_code&state=test_state&extra=ignored")
        .expect("the callback to parse");
    assert_eq!(callback.code, "test_auth_code");
    assert_eq!(callback.state, "test_state");
}

#[test]
fn test_oauth_callback_parse_query_missing_code() {
    let result = OAuthCallback::parse_query("state=test_state");
    assert!(result.is_err());
    assert!(result.expect_err("an error").to_string().contains("code"));
}

#[test]
fn test_oauth_callback_parse_query_missing_state() {
    let result = OAuthCallback::parse_query("code=test_auth_code");
    assert!(result.is_err());
    assert!(result.expect_err("an error").to_string().contains("state"));
}

#[test]
fn test_oauth_callback_parse_query_empty_code() {
    let result = OAuthCallback::parse_query("code=&state=test_state");
    assert!(result.is_err());
}

#[test]
fn test_oauth_callback_parse_query_empty_state() {
    let result = OAuthCallback::parse_query("code=test_auth_code&state=");
    assert!(result.is_err());
}

#[test]
fn test_oauth_callback_parse_query_url_encoded_values() {
    let callback = OAuthCallback::parse_query("code=abc%20def&state=test%3Dstate")
        .expect("the callback to parse");
    assert_eq!(callback.code, "abc def");
    assert_eq!(callback.state, "test=state");
}

#[test]
fn test_oauth_callback_parse_query_error_response() {
    let result = OAuthCallback::parse_query(
        "error=access_denied&error_description=User%20denied%20access&state=abc",
    );
    assert!(result.is_err());
    let err_msg = result.expect_err("an error").to_string();
    assert!(
        err_msg.contains("access_denied"),
        "unexpected error: {}",
        err_msg
    );
    // Reflected text is never echoed: the description stays out of the message.
    assert!(
        !err_msg.contains("User denied access"),
        "reflected error_description leaked: {}",
        err_msg
    );
}

#[test]
fn test_oauth_callback_parse_query_error_unsafe_code_is_not_reflected() {
    let result = OAuthCallback::parse_query(
        "error=http%3A%2F%2Fleaky.example%2Fpath%3Fsecret%3Dx&state=abc",
    );
    let err = result.expect_err("an error");
    let rendered = format!("{err} {err:#} {err:?}");
    assert!(
        !rendered.contains("leaky.example"),
        "reflected error text leaked: {rendered}"
    );
    assert!(rendered.contains("unknown"), "unexpected: {rendered}");
}

#[test]
fn test_oauth_callback_parse_query_error_without_description() {
    let result = OAuthCallback::parse_query("error=server_error&state=abc");
    assert!(result.is_err());
    let err_msg = result.expect_err("an error").to_string();
    assert!(
        err_msg.contains("server_error"),
        "unexpected error: {}",
        err_msg
    );
}
