FROM rust:1-slim-trixie AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p hypinu-server

FROM debian:trixie-slim
COPY --from=build /src/target/release/hypinu-server /usr/local/bin/
ENV HYPINU_ADDR=0.0.0.0:3333
USER nobody
EXPOSE 3333
CMD ["hypinu-server"]
