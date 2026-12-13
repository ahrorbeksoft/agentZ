use super::*;

/// A JWT with this `exp`, signed with nothing: only its claims are read.
fn jwt(exp: u64) -> String {
    let encode = |json: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
    format!(
        "{}.{}.signature",
        encode(r#"{"alg":"RS256"}"#),
        encode(&format!(r#"{{"exp":{exp},"sub":"user"}}"#))
    )
}

fn auth_json(exp: u64, last_refresh: &str) -> String {
    serde_json::json!({
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "id",
            "access_token": jwt(exp),
            "refresh_token": "rt-single-use",
            "account_id": "acct",
        },
        "last_refresh": last_refresh,
    })
    .to_string()
}

fn mode(path: &Path) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        0o600
    }
}

#[test]
fn codex_copies_blank_the_refresh_token_and_keep_the_rest() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    let auth = auth_json(1_900_000_000, "2026-12-10T09:00:00Z");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(source.join("auth.json"), &auth).expect("auth.json");
    let sync = LoginSync::CodexAuth("auth.json".into());

    let copy = sync
        .export(&source, false)
        .expect("export")
        .expect("a login");
    let LoginCopy::Files(files) = &copy else {
        panic!("Codex sends its auth.json: {copy:?}");
    };
    let sent: serde_json::Value = serde_json::from_str(&files[0].contents).expect("json");
    // Blank, never left out: Codex can't read an auth.json without it.
    assert_eq!(sent["tokens"]["refresh_token"], "");
    assert_eq!(sent["last_refresh"], "2026-12-10T09:00:00Z");
    assert_eq!(sent["tokens"]["access_token"], jwt(1_900_000_000).as_str());
    // The source keeps its own.
    assert!(
        std::fs::read_to_string(source.join("auth.json"))
            .expect("read")
            .contains("rt-single-use")
    );

    assert!(!sync.store(&target, &copy).expect("store"));
    let stored = target.join("auth.json");
    assert_eq!(
        std::fs::read_to_string(&stored).expect("read"),
        files[0].contents
    );
    assert_eq!(mode(&stored), 0o600);

    // Nothing outside the login is written.
    let stray = LoginCopy::Files(vec![SyncedFile {
        path: "config.toml".into(),
        contents: "model = 'x'".into(),
    }]);
    assert!(sync.store(&target, &stray).is_err());

    sync.forget(&target).expect("forget");
    assert!(!stored.exists());
}

#[test]
fn codex_renews_ahead_of_its_token_and_its_eight_days() {
    let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let fresh = CodexLogin::read(&auth_json(1_800_000_000 + 5 * 3600, "2027-01-15T08:00:00Z"));
    assert_eq!(
        fresh.expires_at,
        Some(UNIX_EPOCH + Duration::from_secs(1_800_000_000 + 5 * 3600))
    );
    // 2027-01-15T08:00:00Z is 1_800_000_000 - 0.
    assert_eq!(
        fresh.last_refresh,
        Some(UNIX_EPOCH + Duration::from_secs(1_800_000_000))
    );
    assert!(!fresh.needs_renewal(now));
    assert!(!fresh.nears_expiry(now));

    let expiring = CodexLogin::read(&auth_json(1_800_000_000 + 20 * 60, "2027-01-15T08:00:00Z"));
    assert!(expiring.needs_renewal(now));
    assert!(expiring.nears_expiry(now));

    // Seven days after Codex last renewed it, though its token is good for hours yet.
    let week_old = CodexLogin::read(&auth_json(1_800_000_000 + 5 * 3600, "2027-01-08T08:00:00Z"));
    assert!(week_old.needs_renewal(now));
    assert!(!week_old.nears_expiry(now));

    assert_eq!(CodexLogin::read("not json"), CodexLogin::default());
    assert!(!CodexLogin::default().needs_renewal(now));
}

#[test]
fn devin_copies_its_credentials_alone() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    let sync = LoginSync::Files(vec![".local/share/devin/credentials.toml".into()]);
    assert_eq!(sync.export(&source, false).expect("export"), None);

    let credentials = source.join(".local/share/devin/credentials.toml");
    std::fs::create_dir_all(credentials.parent().expect("folder")).expect("folder");
    std::fs::write(&credentials, "windsurf_api_key = \"key\"\n").expect("credentials");
    std::fs::write(source.join(".local/share/devin/sessions.db"), "sessions").expect("sessions");
    let copy = sync
        .export(&source, false)
        .expect("export")
        .expect("a login");
    sync.store(&target, &copy).expect("store");
    let stored = target.join(".local/share/devin/credentials.toml");
    assert_eq!(
        std::fs::read_to_string(&stored).expect("read"),
        "windsurf_api_key = \"key\"\n"
    );
    assert_eq!(mode(&stored), 0o600);
    assert!(!target.join(".local/share/devin/sessions.db").exists());
}

#[test]
fn long_lived_tokens_and_keys() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    let sync = LoginSync::Token(TokenLogin {
        variable: "CLAUDE_CODE_OAUTH_TOKEN".into(),
        prefix: "sk-ant-oat01-".into(),
        ..TokenLogin::default()
    });
    // Nothing to send until the token is made.
    assert_eq!(sync.export(&source, false).expect("export"), None);
    store_long_lived_token(&source, "sk-ant-oat01-abc").expect("keep");
    let copy = sync
        .export(&source, false)
        .expect("export")
        .expect("a login");
    assert_eq!(copy, LoginCopy::Token("sk-ant-oat01-abc".into()));
    sync.store(&target, &copy).expect("store");
    assert_eq!(
        synced_token(&target).expect("read").as_deref(),
        Some("sk-ant-oat01-abc")
    );
    assert_eq!(mode(&target.join(LONG_LIVED_TOKEN_FILE)), 0o600);
    sync.forget(&target).expect("forget");
    assert_eq!(synced_token(&target).expect("read"), None);

    // An account that logs in with a key sends its key, whatever the agent's login.
    super::super::store_key(&source, Some("sk-key")).expect("key");
    let key = sync.export(&source, true).expect("export").expect("a key");
    assert_eq!(key, LoginCopy::Key("sk-key".into()));
    assert!(sync.store(&target, &key).expect("store"));
    assert_eq!(
        super::super::stored_key(&target).expect("read").as_deref(),
        Some("sk-key")
    );
    assert!(LoginSync::KeyAccounts.export(&source, false).is_err());
    assert_ne!(login_sha256(&copy), login_sha256(&key));
}

#[test]
fn antigravity_never_syncs() {
    let dir = tempfile::tempdir().expect("temp dir");
    super::super::store_key(dir.path(), Some("gemini-key")).expect("key");
    assert!(LoginSync::Never.export(dir.path(), true).is_err());
    assert!(LoginSync::Never.export(dir.path(), false).is_err());
    assert!(
        LoginSync::Never
            .store(dir.path(), &LoginCopy::Key("gemini-key".into()))
            .is_err()
    );
    assert_eq!(LoginSync::Never.support(), LoginSyncSupport::Never);
}

#[test]
fn tokens_are_found_in_what_setup_token_printed() {
    let printed = "Opening browser to sign in…\n\n✓ Long-lived authentication token created \
                   successfully!\n\nYour OAuth token (valid for 1 year):\n\n\
                   sk-ant-oat01-Ab_c-123\n\nStore this token securely.";
    assert_eq!(
        find_token(printed, "sk-ant-oat01-").as_deref(),
        Some("sk-ant-oat01-Ab_c-123")
    );
    assert_eq!(find_token("sk-ant-oat01-", "sk-ant-oat01-"), None);
    assert_eq!(find_token("nothing here", "sk-ant-oat01-"), None);
}

#[test]
fn pull_tokens_are_kept_for_the_user_only() {
    let dir = tempfile::tempdir().expect("temp dir");
    assert!(target_tokens(dir.path()).expect("read").is_empty());
    let tokens = BTreeMap::from([("machine-proton".to_string(), "secret".to_string())]);
    set_target_tokens(dir.path(), &tokens).expect("write");
    assert_eq!(target_tokens(dir.path()).expect("read"), tokens);
    assert_eq!(mode(&dir.path().join(TARGET_TOKENS_FILE)), 0o600);
    set_target_tokens(dir.path(), &BTreeMap::new()).expect("write");
    assert!(!dir.path().join(TARGET_TOKENS_FILE).exists());

    let access = PullAccess {
        token: "secret".into(),
        fingerprint: "ab".into(),
        addresses: vec!["100.64.0.1:7400".into()],
    };
    set_pull_access(dir.path(), &access).expect("write");
    assert_eq!(pull_access(dir.path()).expect("read"), Some(access));
    assert_eq!(mode(&dir.path().join(PULL_ACCESS_FILE)), 0o600);
}
