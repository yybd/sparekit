# A Linux desktop with nobody at it: a screen that exists only in memory, a window
# manager, and the programs that press keys and take pictures. The checks in this folder
# run sparekit's packages on it. See README.md.
FROM debian:bookworm-slim
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
      xvfb openbox xdotool imagemagick dbus dbus-x11 \
      zenity kdialog \
      libwebkit2gtk-4.1-0 libayatana-appindicator3-1 libgtk-3-0 \
      git python3 ca-certificates fonts-dejavu-core xdg-utils \
    && rm -rf /var/lib/apt/lists/* \
    && dbus-uuidgen > /etc/machine-id \
    && useradd -m -u 1000 dev
