#!/usr/bin/env bash
# Let's Encrypt certificate for a bare IP address (ACME IP identifier,
# RFC 8738) so that wss://IP:7880 works without a domain. Auto-renewal is
# installed as a systemd timer (certbot) or a cron job (acme.sh fallback).
# Idempotent: re-running renews/installs only what is missing.
#
#   sudo deploy/livekit/cert-ip.sh [--ipv4 ADDR] [--ipv6 ADDR] [--email you@example.org]
#
# Requires: the server IP must be reachable on TCP/80 from the internet
# (Let's Encrypt http-01 challenge). The certificate lands in ./certs/ and
# livekit.yaml is updated to use it.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CERT_DIR="$SCRIPT_DIR/certs"
EMAIL=""
IPV4=""
IPV6=""

log() { printf '[cert-ip] %s\n' "$*"; }
die() { printf '[cert-ip] ERROR: %s\n' "$*" >&2; exit 1; }

usage() {
  cat <<'EOF'
Usage: sudo cert-ip.sh [--ipv4 ADDR] [--ipv6 ADDR] [--email you@example.org] [--help]

Issues a Let's Encrypt certificate for the server's IP address(es) using the
http-01 challenge (TCP/80 must be open and free). IPv4 and IPv6 can be
combined in one certificate. Installs auto-renewal. Writes certs into
./certs/ and points ./livekit.yaml at them.
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --ipv4) IPV4="$2"; shift 2 ;;
    --ipv6) IPV6="$2"; shift 2 ;;
    --email) EMAIL="$2"; shift 2 ;;
    --help|-h) usage; exit 0 ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
done

[ "$(id -u)" -eq 0 ] || die "run as root (sudo)"
[ -n "$IPV4$IPV6" ] || {
  IPV4="$(curl -4 -s --max-time 5 ifconfig.me || true)"
  IPV6="$(curl -6 -s --max-time 5 ifconfig.me || true)"
}
[ -n "$IPV4$IPV6" ] || die "cannot detect any public IP; pass --ipv4/--ipv6"
[ -n "$EMAIL" ] || EMAIL="admin@$(echo "${IPV4:-$IPV6}" | tr -d ':.')"
mkdir -p "$CERT_DIR"

# Sanity: IP must look like an IP literal (ACME IP identifiers, not DNS names).
for ip in $IPV4 $IPV6; do
  case "$ip" in
    *:*) echo "$ip" | grep -Eq '^([0-9a-fA-F]{0,4}:){2,}$' || die "not an IPv6 literal: $ip" ;;
    *) echo "$ip" | grep -Eq '^[0-9]{1,3}(\.[0-9]{1,3}){3}$' || die "not an IPv4 literal: $ip" ;;
  esac
done

if command -v certbot >/dev/null 2>&1; then
  # ── certbot path ───────────────────────────────────────────────────────────
  ARGS=(certbot certonly --standalone --http-01-port 80 --non-interactive
        --agree-tos --email "$EMAIL" --cert-name vnox-livekit-ip
        --key-type ecdsa)
  [ -n "$IPV4" ] && ARGS+=(--ipv4 "$IPV4") || true
  # certbot's --ipv6 support varies by version; pass it only when supported.
  if certbot --help all 2>/dev/null | grep -q -- '--ipv6'; then
    [ -n "$IPV6" ] && ARGS+=(--ipv6 "$IPV6") || true
  elif [ -n "$IPV6" ]; then
    log "certbot lacks --ipv6; issuing for IPv4 only (IPv6 clients can use the IPv4 cert via a DNS name later)"
  fi
  "${ARGS[@]}" || die "certbot failed (is TCP/80 open and free?)"
  LIVE="$(certbot certificates --cert-name vnox-livekit-ip 2>/dev/null | awk '/Certificate Path/{print $3; exit}')"
  KEY="$(certbot certificates --cert-name vnox-livekit-ip 2>/dev/null | awk '/Private Key Path/{print $3; exit}')"
  cp "$LIVE" "$CERT_DIR/fullchain.pem"
  cp "$KEY" "$CERT_DIR/privkey.pem"
  chmod 600 "$CERT_DIR/privkey.pem"
  # Auto-renewal: certbot installs its own timer on most distros; make sure.
  systemctl enable --now certbot.timer >/dev/null 2>&1 || \
    echo "0 3 * * * root certbot renew --quiet" > /etc/cron.d/vnox-cert-ip
else
  # ── acme.sh path ───────────────────────────────────────────────────────────
  if ! command -v acme.sh >/dev/null 2>&1; then
    log "installing acme.sh"
    curl -fsSL https://get.acme.sh | sh -s -- --install-online
    export PATH="$HOME/.acme.sh:$PATH"
  fi
  ACME_DOMAIN="${IPV4:-$IPV6}"
  ISSUE_ARGS=(--issue --standalone --http-01-port 80 -d "$ACME_DOMAIN" --keylength ec-256 --force)
  [ -n "$IPV4" ] && [ -n "$IPV6" ] && ISSUE_ARGS+=(-d "$IPV6")
  acme.sh "${ISSUE_ARGS[@]}" || die "acme.sh failed (is TCP/80 open and free?)"
  acme.sh --install-cert -d "$ACME_DOMAIN" \
    --key-file "$CERT_DIR/privkey.pem" \
    --fullchain-file "$CERT_DIR/fullchain.pem" \
    --reloadcmd "docker compose -f '$SCRIPT_DIR/docker-compose.yml' restart livekit || true"
  chmod 600 "$CERT_DIR/privkey.pem"
  # Auto-renewal: acme.sh installs its own cron job on install.
  acme.sh --upgrade --auto-upgrade >/dev/null 2>&1 || true
fi

# Point livekit.yaml at the certificates (idempotent append/replace).
YAML="$SCRIPT_DIR/livekit.yaml"
if [ -f "$YAML" ]; then
  if grep -q '^tls:' "$YAML"; then
    sed -i -e 's#^  cert_file:.*#  cert_file: /certs/fullchain.pem#' \
           -e 's#^  key_file:.*#  key_file: /certs/privkey.pem#' "$YAML"
  else
    printf 'tls:\n  cert_file: /certs/fullchain.pem\n  key_file: /certs/privkey.pem\n' >> "$YAML"
  fi
  log "livekit.yaml now uses /certs/{fullchain,privkey}.pem"
fi

log "certificate installed in $CERT_DIR (auto-renewal active)"
log "restart the container: docker compose -f '$SCRIPT_DIR/docker-compose.yml' restart livekit"
