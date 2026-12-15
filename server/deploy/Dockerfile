# MJ Fast Get DM — litsenziya serveri (multi-stage build)
# Build: docker build -f server/deploy/Dockerfile -t mjfg-license-server .   (repo ildizidan)
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release -p mjfg-license-server

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home /data mjfg \
    && mkdir -p /data && chown mjfg /data
COPY --from=build /src/target/release/mjfg-license-server /usr/local/bin/
USER mjfg
ENV MJFG_DATA_DIR=/data MJFG_BIND=0.0.0.0:8080
VOLUME ["/data"]
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s CMD ["/bin/sh", "-c", "exec 3<>/dev/tcp/127.0.0.1/8080 || exit 1"]
ENTRYPOINT ["mjfg-license-server"]
CMD ["serve"]
