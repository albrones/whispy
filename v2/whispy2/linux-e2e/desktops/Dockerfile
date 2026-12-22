# Ubuntu LTS with GNOME Shell and KDE's KWin, both run headless by inside.sh:
# the two big desktops that offer no virtual keyboard to a Wayland client.
FROM ubuntu:26.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    systemd systemd-sysv dbus dbus-user-session procps ca-certificates \
    gnome-shell kwin-wayland libgl1-mesa-dri wayland-utils wl-clipboard foot libnotify-bin python3-dbus python3-gi \
    libasound2t64 libasound2-plugins libxkbcommon0 libglib2.0-bin pulseaudio pulseaudio-utils \
    && rm -rf /var/lib/apt/lists/*
RUN useradd -m -s /bin/bash e2e && mkdir -p /var/lib/systemd/linger && touch /var/lib/systemd/linger/e2e
RUN for unit in systemd-binfmt.service systemd-networkd.service systemd-networkd.socket systemd-resolved.service; do \
      ln -sf /dev/null "/etc/systemd/system/$unit"; done
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
