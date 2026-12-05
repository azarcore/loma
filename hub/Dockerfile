# Loma Hub: the Loma Hub program, Node-RED (device layer), Mosquitto (MQTT)
# and Tailscale (remote access) in one container. Build from the repo root:
#   docker build -t loma-hub -f hub/Dockerfile .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release -p loma-hub

FROM node:20-bookworm-slim
LABEL org.opencontainers.image.source="https://github.com/azarcore/loma" \
      org.opencontainers.image.title="Loma Hub" \
      org.opencontainers.image.description="Sensors for Loma: pairs with Loma, collects readings, keeps their history." \
      org.opencontainers.image.licenses="Apache-2.0"
RUN apt-get update \
 && apt-get install -y --no-install-recommends mosquitto mosquitto-clients tini curl ca-certificates \
 && curl -fsSL https://pkgs.tailscale.com/stable/debian/bookworm.noarmor.gpg \
      -o /usr/share/keyrings/tailscale-archive-keyring.gpg \
 && curl -fsSL https://pkgs.tailscale.com/stable/debian/bookworm.tailscale-keyring.list \
      -o /etc/apt/sources.list.d/tailscale.list \
 && apt-get update \
 && apt-get install -y --no-install-recommends tailscale \
 && rm -rf /var/lib/apt/lists/* \
 && npm install -g --omit=dev node-red@4 \
 && npm cache clean --force
COPY --from=build /src/target/release/loma-hub /usr/local/bin/loma-hub
COPY hub/ /opt/loma-hub/
ENV LOMA_DATA=/data LOMA_PORT=7811 LOMA_MQTT=127.0.0.1:1883
EXPOSE 7811 1883
VOLUME /data
ENTRYPOINT ["tini", "--"]
CMD ["sh", "/opt/loma-hub/start.sh"]
