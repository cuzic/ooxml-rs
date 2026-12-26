# Spike S1a (ADR-0037): pinned LibreOffice renderer.
# Matches .github/workflows/libreoffice-check.yml: LibreOffice 25.2.7.2 from
# the official .deb archive (SHA-256 verified) on ubuntu:24.04, with fixed
# fonts and poppler-utils (pdftoppm).
FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    TZ=UTC \
    LO_VERSION=25.2.7.2 \
    LO_SHA256=3f6a85c57d2d16a222b219b5eb42aacda82fa8ce9590c90e2f9b649c6e3d1581

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl poppler-utils \
      fonts-dejavu fonts-liberation fonts-noto-cjk \
      libcups2t64 libdbus-1-3 libgl1 libglib2.0-0t64 libice6 libsm6 \
      libx11-xcb1 libxcursor1 libxinerama1 libxrandr2 libxslt1.1 libxt6 \
 && TGZ="LibreOffice_${LO_VERSION}_Linux_x86-64_deb.tar.gz" \
 && curl -fsSL --retry 5 --retry-all-errors --connect-timeout 30 -o "/tmp/$TGZ" \
      "https://downloadarchive.documentfoundation.org/libreoffice/old/${LO_VERSION}/deb/x86_64/$TGZ" \
 && echo "$LO_SHA256  /tmp/$TGZ" | sha256sum -c - \
 && mkdir -p /tmp/lo && tar -xzf "/tmp/$TGZ" -C /tmp/lo \
 && apt-get install -y --no-install-recommends /tmp/lo/*/DEBS/*.deb \
 && rm -rf "/tmp/$TGZ" /tmp/lo \
 && apt-get clean && rm -rf /var/lib/apt/lists/* \
 && if ldd /opt/libreoffice25.2/program/soffice.bin | grep -q "not found"; then \
      ldd /opt/libreoffice25.2/program/soffice.bin | grep "not found"; exit 1; \
    fi \
 && /opt/libreoffice25.2/program/soffice --version | grep -F "$LO_VERSION"

ENV PATH="/opt/libreoffice25.2/program:${PATH}"
