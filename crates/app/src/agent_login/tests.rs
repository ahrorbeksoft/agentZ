use super::*;

fn forwards(page: &str) -> Vec<(String, u16)> {
    loopback_forwards(page)
        .into_iter()
        .map(|forward| (forward.host, forward.port))
        .collect()
}

#[test]
fn forwards_the_ports_login_pages_come_back_to() {
    // Devin's, Codex's and Claude Code's pages, which send the browser back to the agent.
    assert_eq!(
        forwards(
            "https://app.devin.ai/auth/cli/continue?redirect_uri=http%3A%2F%2F127.0.0.1%3A43607\
             %2Fcallback&state=49bcf2a7"
        ),
        [("127.0.0.1".to_string(), 43607)]
    );
    assert_eq!(
        forwards(
            "https://auth.openai.com/oauth/authorize?response_type=code&redirect_uri=\
             http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback&scope=openid"
        ),
        [("localhost".to_string(), 1455)]
    );
    // A page served by the agent itself.
    assert_eq!(
        forwards("http://localhost:8085/start"),
        [("localhost".to_string(), 8085)]
    );
    assert_eq!(
        forwards("https://example.com/login?redirect_uri=http%3A%2F%2F%5B%3A%3A1%5D%3A9000%2F"),
        [("::1".to_string(), 9000)]
    );
    // Device logins and manual codes come back to nothing local.
    assert_eq!(forwards("https://auth.openai.com/codex/device"), []);
    assert_eq!(
        forwards(
            "https://claude.ai/oauth/authorize?code=true&redirect_uri=https%3A%2F%2F\
             console.anthropic.com%2Foauth%2Fcode%2Fcallback"
        ),
        []
    );
    assert_eq!(forwards("http://localhost/no-port"), []);
}
