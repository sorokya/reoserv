FROM rust:alpine3.23@sha256:b9b9d6f45c5f82e9e4fa064028381e9fda9092f38dd880f90d5471355b4711ee AS chef
WORKDIR /app
RUN apk add --no-cache musl-dev openssl-dev && \
    cargo install --locked cargo-chef

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --recipe-path recipe.json --release
COPY . .
RUN cargo build --release

FROM alpine:3.23@sha256:25109184c71bdad752c8312a8623239686a9a2071e8825f20acb8f2198c3f659

EXPOSE 8078
EXPOSE 8079

RUN addgroup --gid 1000 reoserv && \
    adduser \
        -D \
        -g "" \
        -h /home/reoserv \
        -u 1000 \
        -G reoserv \
        reoserv

WORKDIR /reoserv

COPY --from=builder /app/target/release/reoserv ./
COPY README.md LICENSE.txt ./
COPY config ./config
COPY data ./data

RUN chown -R reoserv:reoserv /reoserv

USER reoserv

CMD ["./reoserv"]
