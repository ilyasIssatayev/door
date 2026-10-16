FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 door
COPY --from=build /src/target/release/door-backend /usr/local/bin/door-backend
USER door
ENV PORT=8080
EXPOSE 8080
CMD ["door-backend"]
