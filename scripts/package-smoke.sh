#!/usr/bin/env bash
# Invoked only on a disposable systemd runner/guest. $2 contains both package versions.
set -euo pipefail
family=${1:?deb, rpm or arch}; files=$(realpath "${2:?package artifacts}")
[[ $(id -u) == 0 && ${ROUTEX_PACKAGE_SMOKE:-} == disposable ]]
[[ ! -e /var/lib/routex && ! -e /usr/lib/routex ]]
pkgarch=$(uname -m); case $pkgarch in x86_64) arch=amd64;; aarch64) arch=arm64;; *) exit 2;; esac
ctl=/usr/lib/routex/routexctl
data=/var/lib/routex
socket=routex.socket
unit=routex.service
owner=nspackageuser
useradd --create-home "$owner"
trap 'loginctl disable-linger "$owner" || :; userdel -r "$owner" || :' EXIT
loginctl enable-linger "$owner"
if [[ "$family" == rpm ]]; then
    [[ $(getenforce) == Enforcing ]]
    pkg="$files/repo/routex-1.0.1-$arch.rpm"
    # Require an actual signature failure before importing the test repo key.
    reject_signature() {
        if rpmkeys --define '_pkgverify_level signature' --checksig --verbose "$1" > /tmp/ns-signature.log 2>&1; then
            cat /tmp/ns-signature.log; echo 'Accepted an untrusted package' >&2; exit 1
        fi
        cat /tmp/ns-signature.log
    }
    reject_signature "$pkg"
    cp "$pkg" /tmp/ns-unsigned.rpm
    rpmsign --delsign /tmp/ns-unsigned.rpm
    reject_signature /tmp/ns-unsigned.rpm
    rpmkeys --import "$files/repo/routex.asc"
    rpmkeys --define '_pkgverify_level signature' --checksig --verbose "$pkg"
    cat > /etc/yum.repos.d/routex-test.repo <<EOF
[routex-test]
name=RouteX disposable repo
baseurl=file://$files/repo
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=file://$files/repo/routex.asc
EOF
    dnf -y --refresh --repo=routex-test makecache
    xml="$files/repo/repodata/repomd.xml"
    cp "$xml" "$xml.original"
    printf '\n<!-- damaged metadata -->\n' >> "$xml"
    if dnf -y --refresh --repo=routex-test --setopt=routex-test.skip_if_unavailable=False makecache > /tmp/ns-repo-check.log 2>&1; then
        cat /tmp/ns-repo-check.log
        echo 'DNF accepted changed repository metadata' >&2; exit 1
    fi
    cat /tmp/ns-repo-check.log
    grep -Ei 'signature|OpenPGP|GPG' /tmp/ns-repo-check.log
    mv "$xml.original" "$xml"
    dnf -y --refresh --repo=routex-test makecache
fi
install_version() {
    case $family in
      deb) apt-get -y install "$files/routex-$1-$arch.deb" ;;
      rpm) dnf -y --refresh install "routex-$1-1" ;;
      arch) pacman --noconfirm -U "$files/routex-bin-$1-1-$pkgarch.pkg.tar.zst" ;;
      *) return 2 ;;
    esac
}
remove_package() {
    case $family in
      deb) dpkg --purge routex ;;
      rpm) dnf -y remove routex ;;
      arch) pacman --noconfirm -R routex-bin ;;
    esac
}
if [[ "$family" == deb ]]; then
    apt-get update -qq
fi
install_version 1.0.1
test "$(stat -c '%a:%u' "$data")" = '700:0'
systemctl is-active --quiet "$socket"
test ! -e "$data/owner.json"
if "$ctl" uninstall; then
    echo 'Manual uninstall was allowed on a package-owned installation' >&2; exit 1
fi
systemctl is-active --quiet "$socket"
if [[ "$family" == deb ]]; then
    proof=$files/package-$arch.test
    install -m755 "$proof" /usr/local/bin/ns-package-proof
    env GITHUB_ACTIONS=true RUNNER_ENVIRONMENT=github-hosted ROUTEX_LIFECYCLE_CI=1 ROUTEX_TEST_DEB="$files/routex-1.0.2-$arch.deb" \
      /usr/local/bin/ns-package-proof -test.v -test.run='^TestInstalledDebUpgradeWithLiveRouting$' -test.timeout=5m | tee /tmp/ns-package-proof.log
    grep -F 'PACKAGE_TRAFFIC previous_and_replacement_echo=true' /tmp/ns-package-proof.log
    remove_package
    install_version 1.0.1
fi
"$ctl" enroll --owner "$owner"
systemctl start "$unit"
"$ctl" package upgrade "$family"
test -s "$data/package-maintenance"
systemctl start "$socket"
if systemctl is-active --quiet "$socket"; then echo 'Bypassed the interrupted upgrade' >&2; exit 1; fi
"$ctl" package abort "$family"
systemctl is-active --quiet "$socket"
systemctl is-active --quiet "$unit"
before=$(systemctl show -p MainPID --value "$unit")
test "$before" -gt 1
test "$(systemctl show -p FragmentPath --value "$unit")" = "/usr/lib/systemd/system/$unit" || test "$(realpath "$(systemctl show -p FragmentPath --value "$unit")")" = "/usr/lib/systemd/system/$unit"
systemctl show -p ExecStopPost routex-engine.service | grep -F 'cleanup --engine'
ownerhash=$(sha256sum "$data/owner.json")
if [[ "$family" == arch ]]; then
    # A pre-upgrade .install script alone cannot veto a pacman transaction.
    printf 'incomplete record\n' > "$data/package-maintenance"
    if install_version 1.0.2; then
        echo 'Arch replaced the programs after preparation failed' >&2; exit 1
    fi
    "$ctl" version | grep -F '1.0.1'
    rm -- "$data/package-maintenance"
    test "$(systemctl show -p MainPID --value "$unit")" = "$before"
fi
install -d /etc/systemd/system/routex.service.d
printf '[Service]\nEnvironment=ROUTEX_PACKAGE_TEST=yes\n' > /etc/systemd/system/routex.service.d/smoke.conf
install_version 1.0.2
after=$(systemctl show -p MainPID --value "$unit")
test "$after" -gt 1
test "$before" != "$after"
"$ctl" version | grep -F '1.0.2'
test "$(sha256sum "$data/owner.json")" = "$ownerhash"
test -f /etc/systemd/system/routex.service.d/smoke.conf
test ! -e "$data/package-maintenance"
"$ctl" status
remove_package
test ! -e "$ctl"
test -f "$data/owner.json"
test "$(sha256sum "$data/owner.json")" = "$ownerhash"
if systemctl is-active --quiet "$unit" || systemctl is-active --quiet "$socket"; then
    echo 'Package removal left a unit active' >&2; exit 1
fi
test -f /etc/systemd/system/routex.service.d/smoke.conf
install_version 1.0.1
systemctl disable --now "$socket"
install_version 1.0.2
if systemctl is-active --quiet "$socket" || systemctl is-enabled --quiet "$socket"; then
    echo 'Upgrade reactivated a disabled socket' >&2; exit 1
fi
remove_package
echo "PACKAGE_SMOKE family=$family arch=$arch install=pass upgrade=pass owner=retained dropin=retained removal=pass"
