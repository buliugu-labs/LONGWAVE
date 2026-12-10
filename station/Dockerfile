# ---- build stage ----
FROM rust:1-slim AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY vendor ./vendor
RUN cargo build --release --locked

# ---- runtime stage ----
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/LongwaveStation /usr/local/bin/LongwaveStation

EXPOSE 19080
VOLUME ["/data"]

# 配置/数据/用户/令牌/日志全部落在 /data（挂载卷后重启不丢）
ENTRYPOINT ["LongwaveStation", \
  "--config", "/data/station.json", \
  "--host", "0.0.0.0", \
  "--root", "/data/webdav-data", \
  "--users-file", "/data/users.json", \
  "--tokens-file", "/data/tokens.json", \
  "--providers-file", "/data/providers.json", \
  "--provider-secrets-file", "/data/provider-secrets.json", \
  "--engine-dir", "/data/engine-data", \
  "--log-file", "/data/access.log"]
