//! The OAuth port's unit tests: Zed's `oauth.rs` test module
//! (`references/zed/crates/context_server/src/oauth.rs`), minus the `McpOAuthTokenProvider`
//! cases that test Zed's session plumbing.

use base64::Engine as _;
use sha2::{Digest, Sha256};
use url::Url;

use super::discovery::*;
use super::flow::{PkceChallenge, build_authorization_url, generate_pkce_challenge};
use super::registration::{
    CIMD_URL, ClientRegistrationStrategy, dcr_registration_body, determine_registration_strategy,
};
use super::tokens::{TokenResponse, token_exchange_params, token_refresh_params};

// -- require_https_or_loopback tests ------------------------------------

#[test]
fn test_require_https_or_loopback_accepts_https() {
    let url = Url::parse("https://auth.example.com/token").expect("the URL to parse");
    assert!(require_https_or_loopback(&url).is_ok());
}

#[test]
fn test_require_https_or_loopback_rejects_http_remote() {
    let url = Url::parse("http://auth.example.com/token").expect("the URL to parse");
    assert!(require_https_or_loopback(&url).is_err());
}

#[test]
fn test_require_https_or_loopback_accepts_http_127_0_0_1() {
    let url = Url::parse("http://127.0.0.1:8080/callback").expect("the URL to parse");
    assert!(require_https_or_loopback(&url).is_ok());
}

#[test]
fn test_require_https_or_loopback_accepts_http_ipv6_loopback() {
    let url = Url::parse("http://[::1]:8080/callback").expect("the URL to parse");
    assert!(require_https_or_loopback(&url).is_ok());
}

#[test]
fn test_require_https_or_loopback_accepts_http_localhost() {
    let url = Url::parse("http://localhost:8080/callback").expect("the URL to parse");
    assert!(require_https_or_loopback(&url).is_ok());
}

#[test]
fn test_require_https_or_loopback_rejects_http_non_loopback_ip() {
    let url = Url::parse("http://192.168.1.1:8080/token").expect("the URL to parse");
    assert!(require_https_or_loopback(&url).is_err());
}

#[test]
fn test_require_https_or_loopback_rejects_ftp() {
    let url = Url::parse("ftp://auth.example.com/token").expect("the URL to parse");
    assert!(require_https_or_loopback(&url).is_err());
}

// -- validate_oauth_url (SSRF) tests ------------------------------------

#[test]
fn test_validate_oauth_url_accepts_https_public() {
    let url = Url::parse("https://auth.example.com/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_ok());
}

#[test]
fn test_validate_oauth_url_rejects_private_ipv4_10() {
    let url = Url::parse("https://10.0.0.1/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_rejects_private_ipv4_172() {
    let url = Url::parse("https://172.16.0.1/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_rejects_private_ipv4_192() {
    let url = Url::parse("https://192.168.1.1/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_rejects_link_local() {
    let url = Url::parse("https://169.254.169.254/latest/meta-data/").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_rejects_ipv6_ula() {
    let url = Url::parse("https://[fd12:3456:789a::1]/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_rejects_ipv6_unspecified() {
    let url = Url::parse("https://[::]/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_rejects_ipv4_mapped_ipv6_private() {
    let url = Url::parse("https://[::ffff:10.0.0.1]/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_rejects_ipv4_mapped_ipv6_link_local() {
    let url = Url::parse("https://[::ffff:169.254.169.254]/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_err());
}

#[test]
fn test_validate_oauth_url_allows_http_loopback() {
    // Loopback is permitted (it's our callback server).
    let url = Url::parse("http://127.0.0.1:8080/callback").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_ok());
}

#[test]
fn test_validate_oauth_url_allows_https_public_ip() {
    let url = Url::parse("https://93.184.216.34/token").expect("the URL to parse");
    assert!(validate_oauth_url(&url).is_ok());
}

// -- parse_www_authenticate tests ----------------------------------------

#[test]
fn test_parse_www_authenticate_with_resource_metadata_and_scope() {
    let header = r#"Bearer resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource", scope="files:read user:profile""#;
    let result = parse_www_authenticate(header).expect("the challenge to parse");

    assert_eq!(
        result.resource_metadata.as_ref().map(|u| u.as_str()),
        Some("https://mcp.example.com/.well-known/oauth-protected-resource")
    );
    assert_eq!(
        result.scope,
        Some(vec!["files:read".to_string(), "user:profile".to_string()])
    );
    assert_eq!(result.error, None);
}

#[test]
fn test_parse_www_authenticate_resource_metadata_only() {
    let header = r#"Bearer resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource""#;
    let result = parse_www_authenticate(header).expect("the challenge to parse");

    assert_eq!(
        result.resource_metadata.as_ref().map(|u| u.as_str()),
        Some("https://mcp.example.com/.well-known/oauth-protected-resource")
    );
    assert_eq!(result.scope, None);
}

#[test]
fn test_parse_www_authenticate_bare_bearer() {
    let result = parse_www_authenticate("Bearer").expect("the challenge to parse");
    assert_eq!(result.resource_metadata, None);
    assert_eq!(result.scope, None);
}

#[test]
fn test_parse_www_authenticate_with_error() {
    let header = r#"Bearer error="insufficient_scope", scope="files:read files:write", resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource", error_description="Additional file write permission required""#;
    let result = parse_www_authenticate(header).expect("the challenge to parse");

    assert_eq!(result.error, Some(BearerError::InsufficientScope));
    assert_eq!(
        result.error_description.as_deref(),
        Some("Additional file write permission required")
    );
    assert_eq!(
        result.scope,
        Some(vec!["files:read".to_string(), "files:write".to_string()])
    );
    assert!(result.resource_metadata.is_some());
}

#[test]
fn test_parse_www_authenticate_invalid_token_error() {
    let header = r#"Bearer error="invalid_token", error_description="The access token expired""#;
    let result = parse_www_authenticate(header).expect("the challenge to parse");
    assert_eq!(result.error, Some(BearerError::InvalidToken));
}

#[test]
fn test_parse_www_authenticate_invalid_request_error() {
    let header = r#"Bearer error="invalid_request""#;
    let result = parse_www_authenticate(header).expect("the challenge to parse");
    assert_eq!(result.error, Some(BearerError::InvalidRequest));
}

#[test]
fn test_parse_www_authenticate_unknown_error() {
    let header = r#"Bearer error="some_future_error""#;
    let result = parse_www_authenticate(header).expect("the challenge to parse");
    assert_eq!(result.error, Some(BearerError::Other));
}

#[test]
fn test_parse_www_authenticate_rejects_non_bearer() {
    let result = parse_www_authenticate("Basic realm=\"example\"");
    assert!(result.is_err());
}

#[test]
fn test_parse_www_authenticate_case_insensitive_scheme() {
    let header =
        r#"bearer resource_metadata="https://example.com/.well-known/oauth-protected-resource""#;
    let result = parse_www_authenticate(header).expect("the challenge to parse");
    assert!(result.resource_metadata.is_some());
}

#[test]
fn test_parse_www_authenticate_multiline_style() {
    // Some servers emit the header spread across multiple lines joined by
    // whitespace, as shown in the spec examples.
    let header = "Bearer resource_metadata=\"https://mcp.example.com/.well-known/oauth-protected-resource\",\n                         scope=\"files:read\"";
    let result = parse_www_authenticate(header).expect("the challenge to parse");
    assert!(result.resource_metadata.is_some());
    assert_eq!(result.scope, Some(vec!["files:read".to_string()]));
}

#[test]
fn test_protected_resource_metadata_urls_with_path() {
    let server_url = Url::parse("https://api.example.com/v1/mcp").expect("the URL to parse");
    let urls = protected_resource_metadata_urls(&server_url);

    assert_eq!(urls.len(), 2);
    assert_eq!(
        urls[0].as_str(),
        "https://api.example.com/.well-known/oauth-protected-resource/v1/mcp"
    );
    assert_eq!(
        urls[1].as_str(),
        "https://api.example.com/.well-known/oauth-protected-resource"
    );
}

#[test]
fn test_protected_resource_metadata_urls_without_path() {
    let server_url = Url::parse("https://mcp.example.com").expect("the URL to parse");
    let urls = protected_resource_metadata_urls(&server_url);

    assert_eq!(urls.len(), 1);
    assert_eq!(
        urls[0].as_str(),
        "https://mcp.example.com/.well-known/oauth-protected-resource"
    );
}

#[test]
fn test_auth_server_metadata_urls_with_path() {
    let issuer = Url::parse("https://auth.example.com/tenant1").expect("the URL to parse");
    let urls = auth_server_metadata_urls(&issuer);

    assert_eq!(urls.len(), 3);
    assert_eq!(
        urls[0].as_str(),
        "https://auth.example.com/.well-known/oauth-authorization-server/tenant1"
    );
    assert_eq!(
        urls[1].as_str(),
        "https://auth.example.com/.well-known/openid-configuration/tenant1"
    );
    assert_eq!(
        urls[2].as_str(),
        "https://auth.example.com/tenant1/.well-known/openid-configuration"
    );
}

#[test]
fn test_auth_server_metadata_urls_without_path() {
    let issuer = Url::parse("https://auth.example.com").expect("the URL to parse");
    let urls = auth_server_metadata_urls(&issuer);

    assert_eq!(urls.len(), 2);
    assert_eq!(
        urls[0].as_str(),
        "https://auth.example.com/.well-known/oauth-authorization-server"
    );
    assert_eq!(
        urls[1].as_str(),
        "https://auth.example.com/.well-known/openid-configuration"
    );
}

// -- Canonical server URI tests ------------------------------------------

#[test]
fn test_canonical_server_uri_with_path() {
    let url = Url::parse("https://mcp.example.com/v1/mcp").expect("the URL to parse");
    assert_eq!(canonical_server_uri(&url), "https://mcp.example.com/v1/mcp");
}

#[test]
fn test_canonical_server_uri_strips_trailing_slash() {
    let url = Url::parse("https://mcp.example.com/").expect("the URL to parse");
    assert_eq!(canonical_server_uri(&url), "https://mcp.example.com");
}

#[test]
fn test_canonical_server_uri_preserves_port() {
    let url = Url::parse("https://mcp.example.com:8443").expect("the URL to parse");
    assert_eq!(canonical_server_uri(&url), "https://mcp.example.com:8443");
}

#[test]
fn test_canonical_server_uri_lowercases() {
    let url = Url::parse("HTTPS://MCP.Example.COM/Server/MCP").expect("the URL to parse");
    assert_eq!(
        canonical_server_uri(&url),
        "https://mcp.example.com/Server/MCP"
    );
}

// -- Scope selection tests -----------------------------------------------

#[test]
fn test_select_scopes_prefers_www_authenticate() {
    let www_auth = WwwAuthenticate {
        resource_metadata: None,
        scope: Some(vec!["files:read".into()]),
        error: None,
        error_description: None,
    };
    let resource_meta = ProtectedResourceMetadata {
        resource: Url::parse("https://example.com").expect("the URL to parse"),
        authorization_servers: vec![],
        scopes_supported: Some(vec!["files:read".into(), "files:write".into()]),
    };
    assert_eq!(select_scopes(&www_auth, &resource_meta), vec!["files:read"]);
}

#[test]
fn test_select_scopes_falls_back_to_resource_metadata() {
    let www_auth = WwwAuthenticate {
        resource_metadata: None,
        scope: None,
        error: None,
        error_description: None,
    };
    let resource_meta = ProtectedResourceMetadata {
        resource: Url::parse("https://example.com").expect("the URL to parse"),
        authorization_servers: vec![],
        scopes_supported: Some(vec!["admin".into()]),
    };
    assert_eq!(select_scopes(&www_auth, &resource_meta), vec!["admin"]);
}

#[test]
fn test_select_scopes_empty_when_nothing_available() {
    let www_auth = WwwAuthenticate {
        resource_metadata: None,
        scope: None,
        error: None,
        error_description: None,
    };
    let resource_meta = ProtectedResourceMetadata {
        resource: Url::parse("https://example.com").expect("the URL to parse"),
        authorization_servers: vec![],
        scopes_supported: None,
    };
    assert!(select_scopes(&www_auth, &resource_meta).is_empty());
}

// -- Client registration strategy tests ----------------------------------

#[test]
fn test_registration_strategy_prefers_cimd() {
    let metadata = AuthServerMetadata {
        issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
        authorization_endpoint: Url::parse("https://auth.example.com/authorize")
            .expect("the URL to parse"),
        token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
        revocation_endpoint: None,
        registration_endpoint: Some(
            Url::parse("https://auth.example.com/register").expect("the URL to parse"),
        ),
        scopes_supported: None,
        code_challenge_methods_supported: Some(vec!["S256".into()]),
        client_id_metadata_document_supported: true,
        grant_types_supported: None,
    };
    assert_eq!(
        determine_registration_strategy(&metadata),
        ClientRegistrationStrategy::Cimd {
            client_id: CIMD_URL.to_string(),
        }
    );
}

#[test]
fn test_registration_strategy_falls_back_to_dcr() {
    let reg_endpoint = Url::parse("https://auth.example.com/register").expect("the URL to parse");
    let metadata = AuthServerMetadata {
        issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
        authorization_endpoint: Url::parse("https://auth.example.com/authorize")
            .expect("the URL to parse"),
        token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
        revocation_endpoint: None,
        registration_endpoint: Some(reg_endpoint.clone()),
        scopes_supported: None,
        code_challenge_methods_supported: Some(vec!["S256".into()]),
        client_id_metadata_document_supported: false,
        grant_types_supported: None,
    };
    assert_eq!(
        determine_registration_strategy(&metadata),
        ClientRegistrationStrategy::Dcr {
            registration_endpoint: reg_endpoint,
        }
    );
}

#[test]
fn test_registration_strategy_unavailable() {
    let metadata = AuthServerMetadata {
        issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
        authorization_endpoint: Url::parse("https://auth.example.com/authorize")
            .expect("the URL to parse"),
        token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
        revocation_endpoint: None,
        registration_endpoint: None,
        scopes_supported: None,
        code_challenge_methods_supported: Some(vec!["S256".into()]),
        client_id_metadata_document_supported: false,
        grant_types_supported: None,
    };
    assert_eq!(
        determine_registration_strategy(&metadata),
        ClientRegistrationStrategy::Unavailable,
    );
}

// -- PKCE tests ----------------------------------------------------------

#[test]
fn test_pkce_challenge_verifier_length() {
    let pkce = generate_pkce_challenge().expect("pkce");
    // 32 random bytes → 43 base64url chars (no padding).
    assert_eq!(pkce.verifier.len(), 43);
}

#[test]
fn test_pkce_challenge_is_valid_base64url() {
    let pkce = generate_pkce_challenge().expect("pkce");
    for c in pkce.verifier.chars().chain(pkce.challenge.chars()) {
        assert!(
            c.is_ascii_alphanumeric() || c == '-' || c == '_',
            "invalid base64url character: {}",
            c
        );
    }
}

#[test]
fn test_pkce_challenge_is_s256_of_verifier() {
    let pkce = generate_pkce_challenge().expect("pkce");
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let expected_digest = Sha256::digest(pkce.verifier.as_bytes());
    let expected_challenge = engine.encode(expected_digest);
    assert_eq!(pkce.challenge, expected_challenge);
}

#[test]
fn test_pkce_challenges_are_unique() {
    let a = generate_pkce_challenge().expect("pkce");
    let b = generate_pkce_challenge().expect("pkce");
    assert_ne!(a.verifier, b.verifier);
}

// -- Authorization URL tests ---------------------------------------------

#[test]
fn test_build_authorization_url() {
    let metadata = AuthServerMetadata {
        issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
        authorization_endpoint: Url::parse("https://auth.example.com/authorize")
            .expect("the URL to parse"),
        token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
        revocation_endpoint: None,
        registration_endpoint: None,
        scopes_supported: None,
        code_challenge_methods_supported: Some(vec!["S256".into()]),
        client_id_metadata_document_supported: true,
        grant_types_supported: None,
    };
    let pkce = PkceChallenge {
        verifier: "test_verifier".into(),
        challenge: "test_challenge".into(),
    };
    let url = build_authorization_url(
        &metadata,
        "https://zed.dev/oauth/client-metadata.json",
        "http://127.0.0.1:12345/callback",
        &["files:read".into(), "files:write".into()],
        "https://mcp.example.com",
        &pkce,
        "random_state_123",
    );

    let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(
        pairs
            .get("response_type")
            .expect("the response_type parameter"),
        "code"
    );
    assert_eq!(
        pairs.get("client_id").expect("the client_id parameter"),
        "https://zed.dev/oauth/client-metadata.json"
    );
    assert_eq!(
        pairs
            .get("redirect_uri")
            .expect("the redirect_uri parameter"),
        "http://127.0.0.1:12345/callback"
    );
    assert_eq!(
        pairs.get("scope").expect("the scope parameter"),
        "files:read files:write"
    );
    assert_eq!(
        pairs.get("resource").expect("the resource parameter"),
        "https://mcp.example.com"
    );
    assert_eq!(
        pairs
            .get("code_challenge")
            .expect("the code_challenge parameter"),
        "test_challenge"
    );
    assert_eq!(
        pairs
            .get("code_challenge_method")
            .expect("the code_challenge_method parameter"),
        "S256"
    );
    assert_eq!(
        pairs.get("state").expect("the state parameter"),
        "random_state_123"
    );
}

#[test]
fn test_build_authorization_url_omits_empty_scope() {
    let metadata = AuthServerMetadata {
        issuer: Url::parse("https://auth.example.com").expect("the URL to parse"),
        authorization_endpoint: Url::parse("https://auth.example.com/authorize")
            .expect("the URL to parse"),
        token_endpoint: Url::parse("https://auth.example.com/token").expect("the URL to parse"),
        revocation_endpoint: None,
        registration_endpoint: None,
        scopes_supported: None,
        code_challenge_methods_supported: Some(vec!["S256".into()]),
        client_id_metadata_document_supported: false,
        grant_types_supported: None,
    };
    let pkce = PkceChallenge {
        verifier: "v".into(),
        challenge: "c".into(),
    };
    let url = build_authorization_url(
        &metadata,
        "client_123",
        "http://127.0.0.1:9999/callback",
        &[],
        "https://mcp.example.com",
        &pkce,
        "state",
    );

    let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
    assert!(!pairs.contains_key("scope"));
}

// -- Token exchange / refresh param tests --------------------------------

#[test]
fn test_token_exchange_params() {
    let params = token_exchange_params(
        "auth_code_abc",
        "client_xyz",
        "http://127.0.0.1:5555/callback",
        "verifier_123",
        "https://mcp.example.com",
        None,
    );
    let map: std::collections::HashMap<&str, &str> =
        params.iter().map(|(k, v)| (*k, v.as_str())).collect();

    assert_eq!(map["grant_type"], "authorization_code");
    assert_eq!(map["code"], "auth_code_abc");
    assert_eq!(map["redirect_uri"], "http://127.0.0.1:5555/callback");
    assert_eq!(map["client_id"], "client_xyz");
    assert_eq!(map["code_verifier"], "verifier_123");
    assert_eq!(map["resource"], "https://mcp.example.com");
}

#[test]
fn test_token_refresh_params() {
    let params = token_refresh_params(
        "refresh_token_abc",
        "client_xyz",
        "https://mcp.example.com",
        None,
    );
    let map: std::collections::HashMap<&str, &str> =
        params.iter().map(|(k, v)| (*k, v.as_str())).collect();

    assert_eq!(map["grant_type"], "refresh_token");
    assert_eq!(map["refresh_token"], "refresh_token_abc");
    assert_eq!(map["client_id"], "client_xyz");
    assert_eq!(map["resource"], "https://mcp.example.com");
}

// -- Token response tests ------------------------------------------------

#[test]
fn test_token_response_into_tokens_with_expiry() {
    let response: TokenResponse = serde_json::from_str(
            r#"{"access_token": "at_123", "refresh_token": "rt_456", "expires_in": 3600, "token_type": "Bearer"}"#,
        )
        .expect("the JSON to parse");

    let tokens = response.into_tokens();
    assert_eq!(tokens.access_token, "at_123");
    assert_eq!(tokens.refresh_token.as_deref(), Some("rt_456"));
    assert!(tokens.expires_at.is_some());
}

#[test]
fn test_token_response_into_tokens_minimal() {
    let response: TokenResponse =
        serde_json::from_str(r#"{"access_token": "at_789"}"#).expect("the JSON to parse");

    let tokens = response.into_tokens();
    assert_eq!(tokens.access_token, "at_789");
    assert_eq!(tokens.refresh_token, None);
    assert_eq!(tokens.expires_at, None);
}

// -- DCR body test -------------------------------------------------------

#[test]
fn test_dcr_registration_body_without_server_metadata() {
    // When server metadata is unavailable, include all supported grant types.
    let body = dcr_registration_body("http://127.0.0.1:12345/callback", None, &[]);
    assert_eq!(body["client_name"], "agentZ");
    assert_eq!(body["redirect_uris"][0], "http://127.0.0.1:12345/callback");
    assert_eq!(body["grant_types"][0], "authorization_code");
    assert_eq!(body["grant_types"][1], "refresh_token");
    assert_eq!(body["response_types"][0], "code");
    assert_eq!(body["token_endpoint_auth_method"], "none");
    assert!(body.get("scope").is_none());
}

#[test]
fn test_dcr_registration_body_mirrors_server_grant_types() {
    // When the server only supports authorization_code, omit refresh_token.
    let server_types = vec!["authorization_code".to_string()];
    let body = dcr_registration_body("http://127.0.0.1:12345/callback", Some(&server_types), &[]);
    assert_eq!(body["grant_types"][0], "authorization_code");
    assert!(body["grant_types"].as_array().expect("an array").len() == 1);

    // When the server supports both, include both.
    let server_types = vec![
        "authorization_code".to_string(),
        "refresh_token".to_string(),
    ];
    let body = dcr_registration_body("http://127.0.0.1:12345/callback", Some(&server_types), &[]);
    assert_eq!(body["grant_types"][0], "authorization_code");
    assert_eq!(body["grant_types"][1], "refresh_token");
}

#[test]
fn test_dcr_registration_body_mirrors_server_scopes() {
    // When the server requests certain scopes, include those in the request
    let scopes = vec!["mcp".to_string(), "read_api".to_string()];
    let body = dcr_registration_body("http://127.0.0.1:12345/callback", None, &scopes);
    assert_eq!(body["scope"], "mcp read_api");
}

/// A server that couldn't be read takes no sign-in with it: it has it once it's back.
#[test]
fn sign_ins_stay_while_a_server_cannot_be_read() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let url = "https://mcp.example.com/mcp";
    let kept = format!(
        r#"[{{
            "name": "docs", "url": "{url}", "issuer": "https://example.com",
            "token_endpoint": "https://example.com/token", "resource": "{url}",
            "registration": {{"client_id": "agentz", "via": "Configured"}},
            "tokens": {{"access_token": "a", "refresh_token": "r"}},
            "signed_in_at": {{"secs_since_epoch": 1, "nanos_since_epoch": 0}}
        }}]"#
    );
    std::fs::write(data_dir.path().join("mcp-sign-ins.json"), kept).expect("writes");
    let has_sign_in = |servers: &str| {
        std::fs::write(data_dir.path().join("mcp-servers.json"), servers).expect("writes");
        let servers = crate::mcp_servers::load(data_dir.path());
        super::SignIns::load(data_dir.path(), &servers)
            .grant("docs", url)
            .is_some()
    };
    assert!(!has_sign_in("[]"), "deleted, its sign-in is stale");
    assert!(has_sign_in(r#"[{"name": "docs", "transport": 7}]"#));
    assert!(has_sign_in(r#"[{"name": "docs""#));
}
