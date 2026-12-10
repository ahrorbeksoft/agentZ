#!/bin/sh
# Makes agentZ's self-signed code-signing certificate, once: agentZ.p12 and its password in
# ~/.agentz-signing (or AGENTZ_SIGNING_DIR), which tooling/bundle-mac.sh signs the app with.
#
# macOS keeps a privacy grant (Full Disk Access, Local Network, Files and Folders) against
# the app's designated requirement. An ad-hoc signature's is the binary's hash, so every
# build looked like a new app and lost its grants; this certificate's is "identifier
# dev.agentz.agentZ and certificate leaf = <its hash>", the same for every build signed with
# it. Lose it and the next build's grants start over, so keep a copy. Releases are signed
# with the same one, from the AGENTZ_SIGNING_P12 and AGENTZ_SIGNING_PASSWORD secrets.
#
#   tooling/make-signing-identity.sh
set -eu

directory=${AGENTZ_SIGNING_DIR:-$HOME/.agentz-signing}
if [ -e "$directory/agentZ.p12" ]; then
    echo "$directory/agentZ.p12 exists already; it's the identity every grant is kept for." >&2
    exit 1
fi
mkdir -p "$directory"
chmod 700 "$directory"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cat > "$scratch/certificate.cnf" <<'EOF'
[req]
distinguished_name = name
x509_extensions = extensions
prompt = no
[name]
CN = agentZ Code Signing
[extensions]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF
# A hundred years: a new certificate is a new identity, which loses every grant.
openssl req -x509 -newkey rsa:2048 -nodes -days 36500 -config "$scratch/certificate.cnf" \
    -keyout "$scratch/key.pem" -out "$scratch/certificate.pem" 2> /dev/null
(umask 077 && openssl rand -hex 24 > "$directory/password")
# macOS's `security import` reads the 3DES PKCS#12 that LibreSSL writes by default.
openssl pkcs12 -export -name "agentZ Code Signing" \
    -inkey "$scratch/key.pem" -in "$scratch/certificate.pem" \
    -passout "file:$directory/password" -out "$directory/agentZ.p12"
chmod 600 "$directory/agentZ.p12"
echo "$directory/agentZ.p12"
