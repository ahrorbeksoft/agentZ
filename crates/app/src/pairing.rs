//! Pairing this browser with a machine (decision 9 A): the machine's address and the code
//! `agentz-server pair` or Settings › Sharing shows. Pasting the pairing link
//! (`https://agent.1lc.uz/pair#<address>/<secret>`), or the line `agentz-server pair` prints
//! (`<address>  482 913`), into either field fills both (the user's comment on 9 A).

// Only the web app pairs this way so far; the desktop app's routes come later (plan step 2).
#![cfg_attr(not(target_family = "wasm"), allow(dead_code))]

/// What a paste names: the machine's address, and the code or the link's secret, which
/// redeem the same pairing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub address: String,
    pub code: String,
}

/// The address and code in `text`, when it's a pairing link or `agentz-server pair`'s
/// output (or a line of it); `None` for a plain address or code.
pub fn parse(text: &str) -> Option<Pairing> {
    if let Some(pairing) = text.split_whitespace().find_map(parse_link) {
        return Some(pairing);
    }
    text.lines().find_map(parse_line)
}

/// `https://agent.1lc.uz/pair#<address>/<secret>`: the address and secret go after the `#`.
fn parse_link(word: &str) -> Option<Pairing> {
    let (_, fragment) = word.split_once("/pair#")?;
    let (address, secret) = fragment.rsplit_once('/')?;
    let address = address.trim();
    let secret = secret.trim();
    (!address.is_empty() && !secret.is_empty() && !address.contains('/')).then(|| Pairing {
        address: address.to_string(),
        code: secret.to_string(),
    })
}

/// `<address>  482 913`, or with the code unspaced.
fn parse_line(line: &str) -> Option<Pairing> {
    let mut words = line.split_whitespace();
    let address = words.next()?;
    let code: String = words.collect();
    let is_code = code.len() == 6 && code.chars().all(|character| character.is_ascii_digit());
    let is_address = address.contains(['.', ':'])
        && !address.chars().all(|character| character.is_ascii_digit());
    (is_code && is_address).then(|| Pairing {
        address: address.to_string(),
        code,
    })
}

/// Whether a browser may pair at `address`: a Tailscale name, as `tailscale serve` serves
/// the machine's listener at (decisions 11 D and 12 A), or 127.0.0.1, the machine the browser
/// runs on, which `agentz-server pair` prints with Browsers alone. Never an address on this
/// network: agent.1lc.uz's page can't reach the listener's TLS there.
pub fn check_browser_address(address: &str) -> anyhow::Result<()> {
    let host = address.trim().trim_end_matches('/');
    let host = host.split_once("://").map_or(host, |(_, rest)| rest);
    let host = host.strip_suffix("/connect").unwrap_or(host);
    let host = match host.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|character| character.is_ascii_digit()) => host,
        _ => host,
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.ends_with(".ts.net") || matches!(host.as_str(), "127.0.0.1" | "localhost") {
        return Ok(());
    }
    anyhow::bail!(
        "A browser reaches a machine at its Tailscale name (devbox1.tail4c2e.ts.net), as its \
         Settings › Sharing shows with Browsers on."
    )
}

/// A code as typed: "482 913" is "482913"; a link's secret stays as it is.
pub fn normalize_code(code: &str) -> String {
    let code = code.trim();
    let digits: String = code
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if digits.len() == 6 && digits.chars().all(|character| character.is_ascii_digit()) {
        digits
    } else {
        code.to_string()
    }
}

/// What this browser is called in a machine's devices, "Chrome on macOS", from its user
/// agent.
pub fn browser_name(agent: &str) -> String {
    // Order matters: Edge's and Chrome's agents name Safari too, and Edge's names Chrome.
    let browser = [
        ("Edg/", "Edge"),
        ("Firefox/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .into_iter()
    .find(|(mark, _)| agent.contains(mark))
    .map_or("A browser", |(_, name)| name);
    let system = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Mac OS X", "macOS"),
        ("Windows", "Windows"),
        ("Linux", "Linux"),
    ]
    .into_iter()
    .find(|(mark, _)| agent.contains(mark))
    .map(|(_, name)| name);
    match system {
        Some(system) => format!("{browser} on {system}"),
        None => browser.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairing(address: &str, code: &str) -> Option<Pairing> {
        Some(Pairing {
            address: address.into(),
            code: code.into(),
        })
    }

    #[test]
    fn a_pasted_link_or_line_fills_both_fields() {
        assert_eq!(
            parse("https://agent.1lc.uz/pair#devbox1.tail4c2e.ts.net/Zq9-secret_x"),
            pairing("devbox1.tail4c2e.ts.net", "Zq9-secret_x")
        );
        assert_eq!(
            parse("  192.168.1.40:7400  482 913  "),
            pairing("192.168.1.40:7400", "482913")
        );
        assert_eq!(
            parse("devbox1.tail4c2e.ts.net 482913"),
            pairing("devbox1.tail4c2e.ts.net", "482913")
        );
        // All of `agentz-server pair`'s output: the link wins, as it names the secret.
        let printed = "  Pair a device with devbox1: open https://agent.1lc.uz and enter\n\n\
                       \x20     192.168.1.40:7400  482 913\n\n\
                       \x20 or open https://agent.1lc.uz/pair#192.168.1.40:7400/abc\n";
        assert_eq!(parse(printed), pairing("192.168.1.40:7400", "abc"));
        let without_link = "  Pair a device with devbox1: open https://agent.1lc.uz and enter\n\n\
                            \x20     192.168.1.40:7400  482 913\n";
        assert_eq!(parse(without_link), pairing("192.168.1.40:7400", "482913"));
    }

    #[test]
    fn plain_addresses_and_codes_are_left_alone() {
        assert_eq!(parse("devbox1.tail4c2e.ts.net"), None);
        assert_eq!(parse("482 913"), None);
        assert_eq!(parse("https://agent.1lc.uz/"), None);
        assert_eq!(normalize_code(" 482 913 "), "482913");
        assert_eq!(normalize_code("Zq9-secret"), "Zq9-secret");
    }

    #[test]
    fn browsers_pair_only_at_tailscale_names() {
        for address in [
            "devbox1.tail4c2e.ts.net",
            "https://devbox1.tail4c2e.ts.net/",
            "devbox1.tail4c2e.ts.net:443",
            "127.0.0.1:7400",
        ] {
            assert!(check_browser_address(address).is_ok(), "{address}");
        }
        for address in [
            "192.168.1.40:7400",
            "devbox1.lan.1lc.uz",
            "100.101.7.12:7400",
        ] {
            assert!(check_browser_address(address).is_err(), "{address}");
        }
    }

    #[test]
    fn browsers_are_named_by_their_agent() {
        let chrome = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
                      (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
        assert_eq!(browser_name(chrome), "Chrome on macOS");
        let safari = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 \
                      (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
        assert_eq!(browser_name(safari), "Safari on iPhone");
        assert_eq!(browser_name(""), "A browser");
    }
}
