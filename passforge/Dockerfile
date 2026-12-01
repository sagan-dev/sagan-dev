FROM --platform=linux/amd64 rust:1.96-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY frontend ./frontend
COPY assets ./assets
RUN cargo build --release --locked --target x86_64-unknown-linux-musl

FROM scratch
COPY --from=build /src/target/x86_64-unknown-linux-musl/release/passforge /passforge
USER 10001:10001
ENV PASSFORGE_ADDR=0.0.0.0:3002
EXPOSE 3002
ENTRYPOINT ["/passforge"]
