use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::io_error::IoError;
use super::client::{HttpMethod, HttpResponse, RemoteProviderClient};
use super::metadata::{AuthType, RemoteProviderMetadata};
use super::models::{ErrorKind, OauthServerMetadata, PartManifest, SigninState};
use super::settings::{RemoteProviderEntry, RemoteProviderSettings};
use super::signin::{ACCOUNT, load_access_token, revoke_stored_tokens, start_interactive_login, store_signed_in};
use super::utils::{is_loopback_host, normalized_url_origin, url_encode, validate_remote_url_security};
use crate::oauth::session::OauthSession;
use crate::oauth::token_store::{MemorySecretBackend, OauthTokenSet, SecureTokenStore};

fn schema(name: &str) -> PathBuf {
    crate::project::env_vars::stock_data_dir().expect("KICAD_CLI is set").join("schemas").join(name)
}

fn metadata_schema() -> PathBuf {
    schema("kicad-remote-provider-metadata-v1.schema.json")
}

pub(super) fn provider_json(auth_type: &str) -> Value {
    let mut auth = json!({ "type": auth_type });
    if auth_type == "oauth2" {
        auth["metadata_url"] = "https://provider.example.test/.well-known/oauth-authorization-server".into();
        auth["client_id"] = "kicad-desktop".into();
        auth["scopes"] = json!(["openid", "parts.read"]);
    }
    json!({
        "provider_name": "Acme Parts",
        "provider_version": "1.0.0",
        "api_base_url": "https://provider.example.test/api",
        "panel_url": "https://provider.example.test/app",
        "session_bootstrap_url": "https://provider.example.test/session/bootstrap",
        "auth": auth,
        "capabilities": { "web_ui_v1": true, "parts_v1": true, "direct_downloads_v1": true, "inline_payloads_v1": true },
        "max_download_bytes": 10485760,
        "supported_asset_types": ["symbol", "footprint", "3dmodel"],
        "parts": { "endpoint_template": "/v1/parts/{part_id}" },
        "documentation_url": "https://provider.example.test/docs",
        "terms_url": "https://provider.example.test/terms",
        "privacy_url": "https://provider.example.test/privacy",
    })
}

fn parse(json: &Value) -> Result<RemoteProviderMetadata, IoError> {
    RemoteProviderMetadata::from_json(json, &metadata_schema())
}

fn provider(auth_type: &str) -> RemoteProviderMetadata {
    parse(&provider_json(auth_type)).expect("the example metadata parses")
}

pub(super) fn manifest_json() -> Value {
    json!({
        "part_id": "acme-res-10k",
        "display_name": "10k Resistor",
        "summary": "10k 0603 thick film resistor",
        "license": "CC-BY-4.0",
        "assets": [
            {
                "asset_type": "symbol", "name": "acme-res-10k.kicad_sym", "content_type": "application/x-kicad-symbol", "size_bytes": 2048,
                "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "download_url": "https://provider.example.test/downloads/acme-res-10k.kicad_sym", "required": true
            },
            {
                "asset_type": "footprint", "name": "R_0603.pretty", "content_type": "application/x-kicad-footprint", "size_bytes": 4096,
                "sha256": "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789",
                "download_url": "https://provider.example.test/downloads/R_0603.pretty", "required": false
            }
        ]
    })
}

#[test]
fn valid_metadata_parses_with_its_urls_capabilities_and_oauth_section() {
    let metadata = provider("oauth2");
    assert_eq!(metadata.provider_name, "Acme Parts");
    assert_eq!(metadata.panel_url, "https://provider.example.test/app");
    assert_eq!(metadata.session_bootstrap_url, "https://provider.example.test/session/bootstrap");
    assert!(metadata.web_ui_v1 && metadata.parts_v1 && metadata.direct_downloads_v1 && metadata.inline_payloads_v1);
    assert_eq!(metadata.auth.kind, AuthType::Oauth2);
    assert_eq!(metadata.auth.metadata_url, "https://provider.example.test/.well-known/oauth-authorization-server");
    assert_eq!(metadata.auth.scopes, ["openid", "parts.read"]);
    assert_eq!(metadata.max_download_bytes, 10485760);
    assert_eq!(metadata.parts_endpoint_template, "/v1/parts/{part_id}");
    assert_eq!(provider("none").auth.kind, AuthType::None);
    assert_eq!(RemoteProviderMetadata::from_json_default(&provider_json("oauth2")).unwrap(), metadata);
}

#[test]
fn metadata_that_breaks_the_schema_or_the_rules_is_refused_with_the_reason() {
    let mut json = provider_json("oauth2");
    json["auth"].as_object_mut().unwrap().remove("metadata_url");
    let error = parse(&json).unwrap_err();
    assert!(error.message().contains("schema validation") && error.message().contains("metadata_url"), "{error}");

    let mut json = provider_json("oauth2");
    json["api_base_url"] = "http://provider.example.test/api".into();
    assert!(parse(&json).unwrap_err().message().contains("api_base_url"));
    json["allow_insecure_localhost"] = true.into();
    json["api_base_url"] = "http://127.0.0.1:8080/api".into();
    json["auth"]["metadata_url"] = "http://127.0.0.1:8080/.well-known/oauth-authorization-server".into();
    parse(&json).expect("loopback over http is allowed when the provider asks for it");

    let mut json = provider_json("oauth2");
    json["capabilities"]["future_magic_v9"] = true.into();
    let error = parse(&json).unwrap_err();
    assert!(error.message().contains("Unsupported provider capability") || error.message().contains("schema validation"), "{error}");

    let mut json = provider_json("oauth2");
    json.as_object_mut().unwrap().remove("panel_url");
    assert!(parse(&json).unwrap_err().message().contains("panel_url"));

    let mut json = provider_json("oauth2");
    json.as_object_mut().unwrap().remove("session_bootstrap_url");
    assert!(parse(&json).unwrap_err().message().contains("session_bootstrap_url"));

    let mut json = provider_json("oauth2");
    json["session_bootstrap_url"] = "https://tokens.example.test/session/bootstrap".into();
    assert!(parse(&json).unwrap_err().message().contains("session_bootstrap_url"));

    let mut json = provider_json("oauth2");
    json["capabilities"] = json!({ "web_ui_v1": true });
    assert!(parse(&json).unwrap_err().message().contains("direct_downloads_v1"));
    let mut json = provider_json("oauth2");
    json["capabilities"]["web_ui_v1"] = false.into();
    assert!(parse(&json).unwrap_err().message().contains("web_ui_v1"));
}

#[test]
fn urls_are_checked_for_https_loopback_and_origin() {
    assert!(validate_remote_url_security("", false, "x").is_ok());
    assert!(validate_remote_url_security("https://a.test/x", false, "x").is_ok());
    assert!(validate_remote_url_security("HTTPS://a.test/x", false, "x").is_ok());
    assert_eq!(validate_remote_url_security("http://a.test/x", true, "label"), Err("label must use HTTPS unless allow_insecure_localhost is enabled for a loopback URL.".into()));
    assert!(validate_remote_url_security("http://localhost:8080/x", false, "x").is_err());
    assert!(validate_remote_url_security("http://localhost:8080/x", true, "x").is_ok());
    assert!(validate_remote_url_security("http://[::1]:8080/x", true, "x").is_ok());
    assert!(validate_remote_url_security("ftp://127.0.0.1/x", true, "x").is_err());
    assert!(is_loopback_host("LocalHost") && is_loopback_host("[::1]") && !is_loopback_host("127.0.0.2"));
    assert_eq!(normalized_url_origin("HTTPS://Provider.Example.test/app?x=1"), "https://provider.example.test:443");
    assert_eq!(normalized_url_origin("http://user@127.0.0.1:8080/x"), "http://127.0.0.1:8080");
    assert_eq!(normalized_url_origin("http://a.test"), "http://a.test:80");
    assert_eq!(normalized_url_origin("not a url"), "");
    assert_eq!(normalized_url_origin(""), "");
    assert_eq!(url_encode("a b/é~-._"), "a%20b%2F%C3%A9~-._");
}

#[test]
fn provider_settings_round_trip_and_keep_secrets_out() {
    let entry = |id: &str, url: &str, label: &str, status: &str| RemoteProviderEntry { provider_id: id.into(), metadata_url: url.into(), display_name_override: format!("{id} display"), last_account_label: label.into(), last_auth_status: status.into() };
    let settings = RemoteProviderSettings {
        providers: vec![
            entry("acme", "https://provider.example.test/.well-known/kicad-remote-provider", "Acme User", "signed_in"),
            entry("local-dev", "http://127.0.0.1:8080/.well-known/kicad-remote-provider", "Local Dev", "signed_out"),
        ],
        last_used_provider_id: "local-dev".into(),
        destination_dir: "${KIPRJMOD}/VendorParts".into(),
        library_prefix: "vendor".into(),
        add_to_global_table: true,
    };
    let json = settings.to_json();
    assert_eq!(RemoteProviderSettings::from_json(&json).unwrap(), settings);
    let dumped = json.to_string();
    for word in ["token", "refresh", "secret", "user_id", "access-token"] {
        assert!(!dumped.contains(word), "{word}");
    }
    assert_eq!(json["providers"][0]["last_account_label"], "Acme User");

    let defaults = RemoteProviderSettings::default();
    assert_eq!((defaults.destination_dir.as_str(), defaults.library_prefix.as_str(), defaults.add_to_global_table), ("${KIPRJMOD}/RemoteLibrary", "remote", false));
    let mut changed = defaults.clone();
    changed.last_used_provider_id = "acme".into();
    assert_eq!(RemoteProviderSettings::from_json(&changed.to_json()).unwrap().last_used_provider_id, "acme");
    assert_eq!(RemoteProviderSettings::from_json(&json!({})).unwrap(), defaults);
    assert!(RemoteProviderSettings::from_json(&json!({ "providers": 3 })).is_err());
}

#[test]
fn a_provider_gets_the_id_of_its_normalized_url_and_is_found_again_by_any_spelling() {
    let id = RemoteProviderSettings::create_provider_id("  HTTPS://Provider.Example.test/.well-known/kicad-remote-provider/ ");
    assert_eq!(id, RemoteProviderSettings::create_provider_id("https://provider.example.test/.well-known/kicad-remote-provider"));
    assert!(id.starts_with("provider-") && id.len() == "provider-".len() + 12);
    let mut settings = RemoteProviderSettings::default();
    let created = settings.upsert_provider("https://Provider.Example.test/x/").clone();
    assert_eq!((created.metadata_url.as_str(), created.last_auth_status.as_str()), ("https://provider.example.test/x", "signed_out"));
    assert_eq!(created.provider_id, RemoteProviderSettings::create_provider_id("https://provider.example.test/x"));
    settings.upsert_provider("https://provider.example.test/x").last_account_label = "Me".into();
    assert_eq!(settings.providers.len(), 1);
    assert_eq!(settings.find_provider_by_metadata_url("HTTPS://provider.example.test/x/").unwrap().last_account_label, "Me");
    assert!(settings.find_provider_by_id(&created.provider_id).is_some() && settings.find_provider_by_id("nope").is_none());
    let loaded = RemoteProviderEntry::from_json(&json!({ "metadata_url": " https://A.test/ " })).unwrap();
    assert_eq!((loaded.metadata_url.as_str(), loaded.provider_id.as_str()), ("https://a.test", RemoteProviderSettings::create_provider_id("https://a.test").as_str()));
}

type Seen = Rc<RefCell<Vec<(HttpMethod, String, String)>>>;

fn scripted(reply: impl Fn(&str) -> (u16, String) + 'static) -> (RemoteProviderClient, Seen) {
    let seen: Seen = Rc::default();
    let log = seen.clone();
    let client = RemoteProviderClient::with_handler(Box::new(move |request| {
        log.borrow_mut().push((request.method, request.url.clone(), request.body.clone()));
        let (status_code, body) = reply(&request.url);
        Ok(HttpResponse { status_code, body })
    }));
    (client, seen)
}

#[test]
fn discovery_reads_the_well_known_document_and_the_oauth_server_metadata() {
    let (client, seen) = scripted(|_| (200, provider_json("oauth2").to_string()));
    let metadata = client.discover_provider("https://provider.example.test/").unwrap();
    assert_eq!(seen.borrow()[0].1, "https://provider.example.test/.well-known/kicad-remote-provider");
    assert_eq!(metadata.provider_name, "Acme Parts");
    assert_eq!(RemoteProviderClient::metadata_discovery_url("https://p.test/.well-known/kicad-remote-provider"), "https://p.test/.well-known/kicad-remote-provider");

    let server = json!({ "issuer": "https://provider.example.test", "authorization_endpoint": "https://provider.example.test/oauth/authorize", "token_endpoint": "https://provider.example.test/oauth/token", "revocation_endpoint": "https://provider.example.test/oauth/revoke" });
    let (client, seen) = scripted(move |_| (200, server.to_string()));
    let oauth = client.fetch_oauth_server_metadata(&metadata).unwrap();
    assert_eq!(seen.borrow()[0].1, "https://provider.example.test/.well-known/oauth-authorization-server");
    assert_eq!((oauth.authorization_endpoint.as_str(), oauth.token_endpoint.as_str()), ("https://provider.example.test/oauth/authorize", "https://provider.example.test/oauth/token"));
    let none = provider("none");
    assert_eq!(client.fetch_oauth_server_metadata(&none).unwrap(), OauthServerMetadata::default());
    assert_eq!(seen.borrow().len(), 1, "a provider without oauth asks no server");

    let bad = OauthServerMetadata::from_json(&json!({ "authorization_endpoint": "http://a.test/a", "token_endpoint": "https://a.test/t" }), false);
    assert!(bad.unwrap_err().message().contains("authorization_endpoint"));
    assert!(OauthServerMetadata::from_json(&json!({ "token_endpoint": "https://a.test/t" }), false).unwrap_err().message().contains("must include"));
}

#[test]
fn a_manifest_comes_from_the_parts_endpoint_with_the_bearer_token_and_keeps_digests_and_sizes() {
    let (client, seen) = scripted(|_| (200, manifest_json().to_string()));
    let metadata = provider("none");
    let manifest = client.fetch_manifest(&metadata, "acme-res-10k", "").unwrap();
    assert_eq!(seen.borrow()[0].1, "https://provider.example.test/api/v1/parts/acme-res-10k");
    assert_eq!(manifest.assets.len(), 2);
    assert_eq!(manifest.assets[0].size_bytes, 2048);
    assert_eq!(manifest.assets[0].sha256, "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef");
    assert!(manifest.assets[0].required && !manifest.assets[1].required);
    let (client, seen) = scripted(|_| (200, manifest_json().to_string()));
    client.fetch_manifest(&metadata, "a/b c", "").unwrap();
    assert_eq!(seen.borrow()[0].1, "https://provider.example.test/api/v1/parts/a%2Fb%20c");

    let oauth = provider("oauth2");
    assert_eq!(RemoteProviderClient::get_sign_in_state(&oauth, ""), SigninState::Required);
    assert_eq!(RemoteProviderClient::get_sign_in_state(&oauth, "t"), SigninState::Available);
    assert_eq!(RemoteProviderClient::get_sign_in_state(&metadata, ""), SigninState::NotRequired);
    let error = client.fetch_manifest(&oauth, "x", "").unwrap_err();
    assert_eq!((error.kind, error.message.as_str()), (ErrorKind::AuthRequired, "Sign in required for this provider."));
    assert_eq!(seen.borrow().len(), 1, "a missing sign in sends no request");

    let mut insecure = manifest_json();
    insecure["assets"][0]["download_url"] = "http://provider.example.test/a".into();
    assert!(PartManifest::from_json(&insecure, &schema("kicad-remote-symbol-manifest-v1.schema.json"), false).unwrap_err().message().contains("download_url"));
    let mut broken = manifest_json();
    broken["assets"][0].as_object_mut().unwrap().remove("sha256");
    assert!(PartManifest::from_json_default(&broken, false).unwrap_err().message().contains("schema validation"));
}

#[test]
fn the_token_requests_carry_the_form_fields_and_the_answers_become_token_sets() {
    let token = json!({ "access_token": "access-123", "refresh_token": "refresh-123", "token_type": "Bearer", "scope": "openid parts.read", "expires_in": 3600 }).to_string();
    let oauth = OauthServerMetadata { authorization_endpoint: "https://p.test/oauth/authorize".into(), token_endpoint: "https://p.test/oauth/token".into(), revocation_endpoint: "https://p.test/oauth/revoke".into(), ..OauthServerMetadata::default() };
    let (client, seen) = scripted(move |_| (200, token.clone()));
    let session = OauthSession { client_id: "kicad-desktop".into(), redirect_uri: "http://127.0.0.1:9000/oauth/callback".into(), code_verifier: "verifier".into(), ..OauthSession::default() };
    let before = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let tokens = client.exchange_authorization_code(&oauth, &session, "test-code").unwrap();
    assert_eq!((tokens.access_token.as_str(), tokens.refresh_token.as_str(), tokens.token_type.as_str(), tokens.scope.as_str()), ("access-123", "refresh-123", "Bearer", "openid parts.read"));
    assert!((before + 3600..=before + 3605).contains(&tokens.expires_at));
    assert_eq!(
        seen.borrow()[0],
        (HttpMethod::Post, "https://p.test/oauth/token".to_owned(), "grant_type=authorization_code&code=test-code&client_id=kicad-desktop&redirect_uri=http%3A%2F%2F127.0.0.1%3A9000%2Foauth%2Fcallback&code_verifier=verifier".to_owned())
    );
    client.refresh_access_token(&oauth, "kicad-desktop", "refresh 123").unwrap();
    assert_eq!(seen.borrow()[1].2, "grant_type=refresh_token&refresh_token=refresh%20123&client_id=kicad-desktop");
    client.revoke_token(&oauth, "kicad-desktop", "access-123").unwrap();
    assert_eq!((seen.borrow()[2].1.as_str(), seen.borrow()[2].2.as_str()), ("https://p.test/oauth/revoke", "token=access-123&client_id=kicad-desktop"));
    client.revoke_token(&OauthServerMetadata::default(), "c", "t").unwrap();
    assert_eq!(seen.borrow().len(), 3, "no revocation endpoint sends nothing");

    let (client, _) = client_with(r#"{"access_token":"a"}"#);
    let tokens = client.refresh_access_token(&oauth, "c", "r").unwrap();
    assert_eq!((tokens.token_type.as_str(), tokens.refresh_token.as_str()), ("Bearer", ""));
    let (client, _) = client_with(r#"{"refresh_token":"a"}"#);
    assert!(client.refresh_access_token(&oauth, "c", "r").unwrap_err().message.starts_with("Remote provider token response was incomplete"));
    let (client, _) = client_with("not json");
    assert!(client.refresh_access_token(&oauth, "c", "r").unwrap_err().message.starts_with("Remote provider returned invalid token JSON"));
}

fn client_with(body: &'static str) -> (RemoteProviderClient, Seen) {
    scripted(move |_| (200, body.to_owned()))
}

#[test]
fn a_status_or_a_transport_failure_becomes_the_error_kind_of_kicad() {
    let metadata = provider("none");
    for (status, kind) in [(401, ErrorKind::AuthRequired), (403, ErrorKind::AccessDenied), (404, ErrorKind::NotFound), (500, ErrorKind::Server), (503, ErrorKind::Server), (302, ErrorKind::InvalidResponse), (400, ErrorKind::InvalidResponse)] {
        let (client, _) = scripted(move |_| (status, String::new()));
        let error = client.fetch_manifest(&metadata, "x", "").unwrap_err();
        assert_eq!((error.kind, error.http_status, error.message), (kind, status, format!("Remote provider request failed with HTTP {status}.")));
    }
    let (client, _) = client_with("{ nope");
    assert_eq!(client.fetch_manifest(&metadata, "x", "").unwrap_err().kind, ErrorKind::InvalidResponse);
    let down = RemoteProviderClient::with_handler(Box::new(|_| Err("Couldn't connect to server".into())));
    let error = down.fetch_manifest(&metadata, "x", "").unwrap_err();
    assert_eq!((error.kind, error.message.as_str()), (ErrorKind::Network, "Couldn't connect to server"));
}

#[test]
fn the_bootstrap_nonce_must_stay_on_the_origin_of_the_bootstrap_endpoint() {
    let metadata = provider("oauth2");
    let (client, seen) = scripted(|_| (200, r#"{"nonce_url":"https://provider.example.test/session/nonce/abc"}"#.to_owned()));
    assert_eq!(client.exchange_bootstrap_nonce(&metadata, "access-123").unwrap(), "https://provider.example.test/session/nonce/abc");
    assert_eq!(seen.borrow()[0].2, r#"{"access_token":"access-123","next_url":"https://provider.example.test/app"}"#);
    let (client, _) = client_with(r#"{"nonce_url":"https://evil.example.test/n"}"#);
    assert!(client.exchange_bootstrap_nonce(&metadata, "t").unwrap_err().message.contains("origin"));
    let (client, _) = client_with(r#"{"nonce_url":"http://provider.example.test/n"}"#);
    assert!(client.exchange_bootstrap_nonce(&metadata, "t").unwrap_err().message.contains("HTTPS"));
    let (client, _) = client_with("{}");
    assert!(client.exchange_bootstrap_nonce(&metadata, "t").unwrap_err().message.contains("nonce URL"));
    let mut bare = metadata;
    bare.session_bootstrap_url.clear();
    assert!(client.exchange_bootstrap_nonce(&bare, "t").unwrap_err().message.contains("session bootstrap URL"));
}

fn serve(routes: Arc<Mutex<Vec<(String, String, String)>>>, port_slot: Arc<Mutex<u16>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    *port_slot.lock().unwrap() = port;
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            let (head, mut body) = loop {
                let count = stream.read(&mut buffer).unwrap_or(0);
                if count == 0 {
                    break (String::new(), Vec::new());
                }
                request.extend_from_slice(&buffer[..count]);
                if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                    break (String::from_utf8_lossy(&request[..end]).into_owned(), request[end + 4..].to_vec());
                }
            };
            let length: usize = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|value| value.trim().parse().unwrap_or(0))).unwrap_or(0);
            while body.len() < length {
                let count = stream.read(&mut buffer).unwrap_or(0);
                if count == 0 {
                    break;
                }
                body.extend_from_slice(&buffer[..count]);
            }
            let first = head.lines().next().unwrap_or_default().to_owned();
            routes.lock().unwrap().push((first.clone(), head.clone(), String::from_utf8_lossy(&body).into_owned()));
            let target = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let port = *port_slot.lock().unwrap();
            let reply = match target.as_str() {
                "/.well-known/kicad-remote-provider" => {
                    let base = format!("http://127.0.0.1:{port}");
                    let mut json = provider_json("oauth2");
                    json["allow_insecure_localhost"] = true.into();
                    for key in ["api_base_url", "panel_url", "session_bootstrap_url"] {
                        json[key] = format!("{base}/{key}").into();
                    }
                    json["auth"]["metadata_url"] = format!("{base}/oauth-metadata").into();
                    Some(json.to_string())
                }
                "/oauth/token" => Some(r#"{"access_token":"served-token","expires_in":60}"#.to_owned()),
                "/redirect" => None,
                _ => Some("{}".to_owned()),
            };
            let reply = match reply {
                Some(body) => format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()),
                None => "HTTP/1.1 302 Found\r\nLocation: /oauth/token\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            };
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    port
}

#[test]
fn the_default_handler_talks_http_to_a_local_server_with_headers_a_form_body_and_a_redirect() {
    let routes = Arc::new(Mutex::new(Vec::new()));
    let port = serve(routes.clone(), Arc::default());
    let client = RemoteProviderClient::default();
    let metadata = client.discover_provider(&format!("http://127.0.0.1:{port}")).expect("a loopback provider over http is allowed by its own metadata");
    assert_eq!(metadata.panel_url, format!("http://127.0.0.1:{port}/panel_url"));
    assert!(metadata.allow_insecure_localhost);
    let oauth = OauthServerMetadata { token_endpoint: format!("http://127.0.0.1:{port}/oauth/token"), ..OauthServerMetadata::default() };
    let session = OauthSession { client_id: "kicad-desktop".into(), redirect_uri: "http://127.0.0.1:1/cb".into(), code_verifier: "v".into(), ..OauthSession::default() };
    let tokens = client.exchange_authorization_code(&oauth, &session, "c o d e").unwrap();
    assert_eq!(tokens.access_token, "served-token");
    let seen = routes.lock().unwrap().clone();
    assert!(seen[0].0.starts_with("GET /.well-known/kicad-remote-provider ") && seen[0].1.contains("Accept: application/json") && seen[0].1.contains("User-Agent: KiCad-RemoteProvider/1.0"), "{:?}", seen[0]);
    assert!(!seen[0].1.contains("User-Agent: Kelvin"));
    assert!(seen[1].0.starts_with("POST /oauth/token ") && seen[1].1.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded") && seen[1].1.contains("Cache-Control: no-store"));
    assert_eq!(seen[1].2, "grant_type=authorization_code&code=c%20o%20d%20e&client_id=kicad-desktop&redirect_uri=http%3A%2F%2F127.0.0.1%3A1%2Fcb&code_verifier=v");
    let (status, body) = crate::http_lib::transport::post_bytes(&format!("http://127.0.0.1:{port}/redirect"), &[], b"x=1").unwrap();
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains("served-token"), "a 302 turns the POST into a GET of the new place");
    assert!(routes.lock().unwrap().last().unwrap().0.starts_with("GET /oauth/token "));
    let down = RemoteProviderClient::default().discover_provider("http://127.0.0.1:1").unwrap_err();
    assert_eq!(down.kind, ErrorKind::Network);
}

fn oauth_server_json() -> String {
    json!({
        "issuer": "https://provider.example.test",
        "authorization_endpoint": "https://provider.example.test/oauth/authorize",
        "token_endpoint": "https://provider.example.test/oauth/token",
        "revocation_endpoint": "https://provider.example.test/oauth/revoke",
    })
    .to_string()
}

fn answers(url: &str) -> (u16, String) {
    if url.ends_with("/oauth/token") {
        (200, json!({ "access_token": "access-new", "token_type": "Bearer", "scope": "openid parts.read", "expires_in": 3600 }).to_string())
    } else if url.ends_with("/oauth/revoke") {
        (200, String::new())
    } else {
        (200, oauth_server_json())
    }
}

pub(super) fn token_store() -> SecureTokenStore {
    SecureTokenStore::new(Box::new(MemorySecretBackend::default()))
}

fn held(access: &str, refresh: &str, expires_at: i64) -> OauthTokenSet {
    OauthTokenSet { access_token: access.into(), refresh_token: refresh.into(), id_token: String::new(), token_type: "Bearer".into(), scope: "openid parts.read".into(), expires_at }
}

fn call_back(authorization_url: &str, code: &str, state: Option<&str>) {
    let port: u16 = authorization_url.split("127.0.0.1%3A").nth(1).unwrap().split("%2F").next().unwrap().parse().unwrap();
    let state = state.map_or_else(|| authorization_url.split("&state=").nth(1).unwrap().split('&').next().unwrap().to_owned(), str::to_owned);
    let request = format!("GET /oauth/callback?code={code}&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        let _ = stream.read_to_string(&mut reply);
    });
}

#[test]
fn an_access_token_that_ends_within_a_minute_is_refreshed_and_keeps_its_refresh_token() {
    let metadata = provider("oauth2");
    let (client, seen) = scripted(answers);
    let mut tokens = token_store();
    let now = 1_000_000;
    assert_eq!(load_access_token(&client, &mut tokens, "p", &metadata, now), "", "nothing is stored");
    tokens.store_tokens("p", ACCOUNT, &held("never-ends", "r", 0));
    assert_eq!(load_access_token(&client, &mut tokens, "p", &metadata, now), "never-ends");
    tokens.store_tokens("p", ACCOUNT, &held("fresh", "r", now + 61));
    assert_eq!(load_access_token(&client, &mut tokens, "p", &metadata, now), "fresh");
    assert!(seen.borrow().is_empty(), "a token that is still good asks no server");
    tokens.store_tokens("p", ACCOUNT, &held("old", "", now + 60));
    assert_eq!(load_access_token(&client, &mut tokens, "p", &metadata, now), "", "an ended token without a refresh token is no token");
    tokens.store_tokens("p", ACCOUNT, &held("old", "refresh-1", now + 59));
    assert_eq!(load_access_token(&client, &mut tokens, "p", &metadata, now), "access-new");
    let stored = tokens.load_tokens("p", ACCOUNT).unwrap();
    assert_eq!((stored.access_token.as_str(), stored.refresh_token.as_str()), ("access-new", "refresh-1"));
    assert_eq!(seen.borrow().last().unwrap().2, "grant_type=refresh_token&refresh_token=refresh-1&client_id=kicad-desktop");
    let (failing, _) = scripted(|url| if url.ends_with("/oauth/token") { (500, String::new()) } else { (200, oauth_server_json()) });
    tokens.store_tokens("p", ACCOUNT, &held("old", "refresh-1", now - 5));
    assert_eq!(load_access_token(&failing, &mut tokens, "p", &metadata, now), "");
    assert_eq!(tokens.load_tokens("p", ACCOUNT).unwrap().access_token, "old", "a refresh that fails keeps the stored tokens");
}

#[test]
fn the_interactive_sign_in_waits_for_the_browser_callback_and_exchanges_the_code() {
    let metadata = provider("oauth2");
    let (client, seen) = scripted(answers);
    assert!(start_interactive_login(&client, &provider("none")).unwrap().is_none());
    assert!(seen.borrow().is_empty(), "a provider without sign-in asks no server");
    let pending = start_interactive_login(&client, &metadata).unwrap().unwrap();
    let url = pending.authorization_url();
    assert!(url.starts_with("https://provider.example.test/oauth/authorize?response_type=code&client_id=kicad-desktop&redirect_uri=http%3A%2F%2F127.0.0.1%3A"), "{url}");
    assert!(url.contains("%2Foauth%2Fcallback&scope=openid%20parts.read&state=") && url.contains("&code_challenge_method=S256&code_challenge="), "{url}");
    call_back(&url, "code-1", None);
    let signed_in = pending.wait_for_tokens(&client, std::time::Duration::from_secs(20)).unwrap();
    assert_eq!((signed_in.access_token.as_str(), signed_in.refresh_token.as_str()), ("access-new", ""));
    let body = seen.borrow().last().unwrap().2.clone();
    assert!(body.starts_with("grant_type=authorization_code&code=code-1&client_id=kicad-desktop&redirect_uri=http%3A%2F%2F127.0.0.1%3A") && body.contains("&code_verifier="), "{body}");
    let mut tokens = token_store();
    tokens.store_tokens("p", ACCOUNT, &held("old", "refresh-kept", 1));
    store_signed_in(&mut tokens, "p", signed_in).unwrap();
    let stored = tokens.load_tokens("p", ACCOUNT).unwrap();
    assert_eq!((stored.access_token.as_str(), stored.refresh_token.as_str()), ("access-new", "refresh-kept"), "a sign-in without a refresh token keeps the earlier one");

    let pending = start_interactive_login(&client, &metadata).unwrap().unwrap();
    call_back(&pending.authorization_url(), "code-2", Some("wrong"));
    assert_eq!(pending.wait_for_tokens(&client, std::time::Duration::from_secs(20)).unwrap_err().message(), "Remote provider sign-in was cancelled or failed.");

    let (refusing, _) = scripted(|url| if url.ends_with("/oauth/token") { (400, String::new()) } else { (200, oauth_server_json()) });
    let pending = start_interactive_login(&refusing, &metadata).unwrap().unwrap();
    call_back(&pending.authorization_url(), "code-3", None);
    assert_eq!(pending.wait_for_tokens(&refusing, std::time::Duration::from_secs(20)).unwrap_err().message(), "Remote provider request failed with HTTP 400.");
}

#[test]
fn signing_out_revokes_the_refresh_token_and_otherwise_the_access_token() {
    let metadata = provider("oauth2");
    let (client, seen) = scripted(answers);
    revoke_stored_tokens(&client, &metadata, &held("access-1", "refresh-1", 0));
    revoke_stored_tokens(&client, &metadata, &held("access-2", "", 0));
    let revoked: Vec<String> = seen.borrow().iter().filter(|(method, url, _)| *method == HttpMethod::Post && url.ends_with("/oauth/revoke")).map(|(_, _, body)| body.clone()).collect();
    assert_eq!(revoked, ["token=refresh-1&client_id=kicad-desktop", "token=access-2&client_id=kicad-desktop"]);
    let (down, _) = scripted(|_| (500, String::new()));
    revoke_stored_tokens(&down, &metadata, &held("a", "r", 0));
}
