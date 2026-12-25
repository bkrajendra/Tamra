#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Keeps what Apple signing and notarising need in the login keychain of a Mac, once for all projects,
# and copies it from there into the secrets of a GitHub repository.
#
#   scripts/apple-secrets.sh save <DeveloperID.p12>              once for the Apple account
#   scripts/apple-secrets.sh check                               what is saved, and whether Apple takes it
#   scripts/apple-secrets.sh push <owner/repo> [environment]     once for each repository
#
# With an environment, only the workflows that may use it can read the secrets. Nothing is written to a
# file: the values go from the keychain to `gh secret set` through a pipe.
set -euo pipefail

SERVICE="github-ci-apple-signing"
NAMES=(APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID)

die() { echo "error: $*" >&2; exit 1; }

kc_put() { # name value
  # -U updates an existing item. The value is passed as an argument, so other processes of this user
  # can see it for a moment, which is acceptable on a personal Mac.
  security add-generic-password -U -s "$SERVICE" -a "$1" -w "$2" >/dev/null
}

kc_get() { # name
  security find-generic-password -s "$SERVICE" -a "$1" -w 2>/dev/null
}

ask() { # prompt [secret]
  local reply
  if [ "${2:-}" = secret ]; then read -r -s -p "$1: " reply; echo >&2; else read -r -p "$1: " reply; fi
  printf '%s' "$reply"
}

certificate() { # openssl pkcs12 options
  # Not a newer openssl from elsewhere, which cannot read what Keychain Access exports.
  kc_get APPLE_CERTIFICATE | base64 -d | P12_PASSWORD=$(kc_get APPLE_CERTIFICATE_PASSWORD) \
    /usr/bin/openssl pkcs12 -passin env:P12_PASSWORD "$@" 2>/dev/null
}

cmd_save() {
  local p12="${1:-}"
  [ -f "$p12" ] || die "usage: $0 save <DeveloperID.p12>"

  local identity
  identity=$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -n1)
  [ -n "$identity" ] || die "no 'Developer ID Application' certificate with its key in your keychain"
  echo "Signing identity: $identity"
  local team="${identity##*(}"; team="${team%)}"
  echo "Team ID:          $team"

  local p12_pw apple_id app_pw
  p12_pw=$(ask "Password of the .p12 file" secret)
  apple_id=$(ask "Apple ID email")
  app_pw=$(ask "App-specific password from account.apple.com" secret)
  [ -n "$apple_id" ] && [ -n "$app_pw" ] || die "Apple ID and app-specific password are required"

  kc_put APPLE_CERTIFICATE "$(base64 -i "$p12" | tr -d '\n')"
  kc_put APPLE_CERTIFICATE_PASSWORD "$p12_pw"
  kc_put APPLE_SIGNING_IDENTITY "$identity"
  kc_put APPLE_ID "$apple_id"
  kc_put APPLE_PASSWORD "$app_pw"
  kc_put APPLE_TEAM_ID "$team"
  echo "Saved in the login keychain under service '$SERVICE'."
}

cmd_check() {
  local name missing=0
  for name in "${NAMES[@]}"; do
    if kc_get "$name" >/dev/null; then echo "saved    $name"; else echo "missing  $name"; missing=1; fi
  done
  [ "$missing" = 0 ] || die "run: $0 save <DeveloperID.p12>"

  local pem subject
  pem=$(certificate -nokeys -clcerts) || die "the saved password does not open the saved .p12 file"
  [[ $pem == *"BEGIN CERTIFICATE"* ]] || die "the .p12 file has no certificate with its private key"
  subject=$(/usr/bin/openssl x509 -noout -subject <<<"$pem")
  echo "$subject"
  [[ $subject == *"Developer ID Application"* ]] || die "this is not a Developer ID Application certificate"
  /usr/bin/openssl x509 -noout -enddate -checkend 0 <<<"$pem" || die "the certificate has expired"
  certificate -nocerts -nodes | grep "BEGIN .*PRIVATE KEY" >/dev/null || die "the .p12 file has no private key"
  echo "The certificate and its key are fine."

  xcrun notarytool history --apple-id "$(kc_get APPLE_ID)" --password "$(kc_get APPLE_PASSWORD)" \
    --team-id "$(kc_get APPLE_TEAM_ID)" >/dev/null || die "Apple does not take the Apple ID with this app-specific password"
  echo "Apple takes the Apple ID and the app-specific password."
}

cmd_push() {
  local repo="${1:-}" environment="${2:-}"
  [ -n "$repo" ] || die "usage: $0 push <owner/repo> [environment]"
  command -v gh >/dev/null || die "GitHub CLI (gh) is not installed"
  local name value target=(--repo "$repo")
  if [ -n "$environment" ]; then target+=(--env "$environment"); fi
  for name in "${NAMES[@]}"; do
    value=$(kc_get "$name") || die "$name is not saved; run: $0 save <DeveloperID.p12>"
    printf '%s' "$value" | gh secret set "$name" "${target[@]}"
  done
  echo "Apple's secrets are set on $repo${environment:+, environment $environment}."
}

case "${1:-}" in
  save) shift; cmd_save "$@" ;;
  check) cmd_check ;;
  push) shift; cmd_push "$@" ;;
  *) echo "usage: $0 save <DeveloperID.p12> | check | push <owner/repo> [environment]" >&2; exit 2 ;;
esac
