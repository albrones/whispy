# A fresh machine of BASE (Ubuntu, Fedora or Arch) with systemd as PID 1 and a
# sudo user, for ../fresh.sh: no Rust, no compiler, no cmake, no git, no curl on
# Ubuntu, no Whispy.
ARG BASE=ubuntu:latest
FROM $BASE
RUN set -eu; \
    if command -v apt-get >/dev/null; then \
      apt-get update; \
      DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        systemd systemd-sysv dbus dbus-user-session sudo procps ca-certificates wget; \
      rm -rf /var/lib/apt/lists/*; \
    elif command -v dnf >/dev/null; then \
      dnf install -y systemd dbus-daemon sudo procps-ng curl; \
    else \
      pacman -Syu --noconfirm --needed systemd dbus sudo procps-ng curl; \
    fi
RUN useradd -m -s /bin/bash e2e && echo 'e2e ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/e2e \
    && mkdir -p /var/lib/systemd/linger && touch /var/lib/systemd/linger/e2e
# The container's network and the host's binfmt_misc are not this systemd's business.
RUN for unit in systemd-binfmt.service systemd-networkd.service systemd-networkd.socket systemd-resolved.service; do \
      ln -sf /dev/null "/etc/systemd/system/$unit"; done
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
