FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
# Cache mounts keep dependencies between deploys. They are not part of the image,
# so the binary is copied out in the same step.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p hypinu-server \
    && cp target/release/hypinu-server /usr/local/bin/

FROM debian:trixie-slim
COPY --from=build /usr/local/bin/hypinu-server /usr/local/bin/
ENV HYPINU_ADDR=0.0.0.0:3333
USER nobody
EXPOSE 3333
CMD ["hypinu-server"]
