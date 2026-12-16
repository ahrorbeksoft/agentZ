//! Checking credentials: signed by the Worker's key, for this machine and the linked
//! account, and not expired.

use super::*;

const MACHINE: &str = "machine-1";
const ACCOUNT: &str = "user-1";

fn key(signer: &TestSigner) -> AccessKey {
    AccessKey::parse(&signer.public_key()).expect("the key parses")
}

#[test]
fn a_signed_credential_is_taken() {
    let signer = TestSigner::new();
    let credential = signer.sign(ACCOUNT, "session-1", MACHINE, 300);
    let claims = verify(&credential, &key(&signer), MACHINE, ACCOUNT, now_secs()).expect("taken");
    assert_eq!(claims.sess, "session-1");
    assert_eq!(claims.acct, ACCOUNT);
    assert_eq!(claims.mach, MACHINE);
    assert!(claims.exp > now_secs());
}

#[test]
fn expired_forged_and_wrong_machine_credentials_are_refused() {
    let signer = TestSigner::new();
    let key = key(&signer);
    let now = now_secs();

    let expired = signer.sign(ACCOUNT, "session-1", MACHINE, -1);
    assert_eq!(
        verify(&expired, &key, MACHINE, ACCOUNT, now),
        Err(AccessRefusal::Expired)
    );
    // Good now, expired once its time has come.
    let short = signer.sign(ACCOUNT, "session-1", MACHINE, 60);
    assert!(verify(&short, &key, MACHINE, ACCOUNT, now).is_ok());
    assert_eq!(
        verify(&short, &key, MACHINE, ACCOUNT, now + 61),
        Err(AccessRefusal::Expired)
    );

    // Signed with another key.
    let forger = TestSigner::new();
    let forged = forger.sign(ACCOUNT, "session-1", MACHINE, 300);
    assert_eq!(
        verify(&forged, &key, MACHINE, ACCOUNT, now),
        Err(AccessRefusal::Forged)
    );
    // Claims changed after signing: a later expiry, another machine.
    let genuine = signer.sign(ACCOUNT, "session-1", MACHINE, 300);
    let (_, signature) = genuine.split_once('.').expect("two parts");
    let altered = signer.sign(ACCOUNT, "session-1", "machine-2", 300);
    let (altered_payload, _) = altered.split_once('.').expect("two parts");
    assert_eq!(
        verify(
            &format!("{altered_payload}.{signature}"),
            &key,
            MACHINE,
            ACCOUNT,
            now
        ),
        Err(AccessRefusal::Forged)
    );

    // Another machine's, or another account's.
    let elsewhere = signer.sign(ACCOUNT, "session-1", "machine-2", 300);
    assert_eq!(
        verify(&elsewhere, &key, MACHINE, ACCOUNT, now),
        Err(AccessRefusal::OtherMachine)
    );
    let others = signer.sign("user-2", "session-9", MACHINE, 300);
    assert_eq!(
        verify(&others, &key, MACHINE, ACCOUNT, now),
        Err(AccessRefusal::OtherAccount)
    );

    // A long-lived device token isn't a credential at all.
    for malformed in ["", "a-device-token", "x.y", "e30.AAAA"] {
        assert!(
            matches!(
                verify(malformed, &key, MACHINE, ACCOUNT, now),
                Err(AccessRefusal::Malformed | AccessRefusal::Forged)
            ),
            "{malformed:?}"
        );
    }
}

#[test]
fn the_key_is_32_bytes_of_url_safe_base64() {
    assert!(AccessKey::parse(&TestSigner::new().public_key()).is_ok());
    assert!(AccessKey::parse("too-short").is_err());
    assert!(AccessKey::parse("").is_err());
}
